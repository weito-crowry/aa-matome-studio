//! したらば系の過去ログ HTML を、DB に保存しやすい形へ変換する処理。
//!
//! HTML は必ずしも妥当な DOM になっていないため、レス番号の境界はアンカーと
//! `dt` / `dd` の並びを生テキストから判定する。一方、本文のタグ除去と entity
//! 復号には HTML パーサを利用する。

use chardetng::EncodingDetector;
use encoding_rs::{Encoding, EUC_JP, SHIFT_JIS, UTF_8};
use regex::Regex;
use scraper::Html;

/// デコード後の HTML と、実際に使用した文字コード名。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DecodedHtml {
    pub text: String,
    pub charset: String,
}

/// HTML から抽出した投稿。`references` は未解決の番号もそのまま持つ。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedPost {
    pub number: i64,
    pub name: Option<String>,
    pub trip: Option<String>,
    pub email: Option<String>,
    pub datetime_text: Option<String>,
    pub uid: Option<String>,
    pub body: String,
    pub references: Vec<i64>,
}

/// 1 ページ分のスレッド。
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedThread {
    pub title: String,
    pub charset: String,
    pub posts: Vec<ParsedPost>,
}

/// Content-Type ヘッダーから charset パラメーターを取得する。
pub fn charset_from_content_type(content_type: Option<&str>) -> Option<String> {
    let content_type = content_type?;
    let expression = Regex::new(r#"(?i)(?:^|;)\s*charset\s*=\s*["']?([^;\s"']+)"#)
        .expect("charset regex is valid");
    expression
        .captures(content_type)
        .and_then(|captures| captures.get(1))
        .map(|value| value.as_str().to_owned())
}

/// meta charset、HTTP charset、chardetng の順に判定して HTML をデコードする。
pub fn decode_html(bytes: &[u8], http_charset: Option<&str>) -> DecodedHtml {
    let meta_charset = charset_from_meta(bytes);
    let declared = meta_charset
        .as_deref()
        .or(http_charset)
        .and_then(encoding_for_label);

    let encoding = declared.unwrap_or_else(|| {
        let mut detector = EncodingDetector::new();
        detector.feed(bytes, true);
        detector.guess(None, true)
    });
    let (text, _, _) = encoding.decode(bytes);

    DecodedHtml {
        text: text.into_owned(),
        charset: canonical_charset_name(encoding).to_owned(),
    }
}

/// バイト列の HTML をスレッドとして解析する。
pub fn parse_thread_html(bytes: &[u8], http_charset: Option<&str>) -> ParsedThread {
    let decoded = decode_html(bytes, http_charset);
    let mut posts = parse_anchored_posts(&decoded.text);
    if posts.is_empty() {
        posts = parse_dt_dd_fallback(&decoded.text);
    }

    ParsedThread {
        title: extract_title(&decoded.text),
        charset: decoded.charset,
        posts,
    }
}

fn charset_from_meta(bytes: &[u8]) -> Option<String> {
    // charset の指定部は ASCII なので、損失を許容しても検出結果には影響しない。
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(8192)]);
    let direct = Regex::new(r#"(?is)<meta\b[^>]*\bcharset\s*=\s*["']?\s*([^\s"'/;>]+)"#)
        .expect("meta charset regex is valid");
    if let Some(value) = direct
        .captures(&head)
        .and_then(|captures| captures.get(1))
        .map(|value| value.as_str().to_owned())
    {
        return Some(value);
    }

    let http_equiv = Regex::new(
        r#"(?is)<meta\b[^>]*\bhttp-equiv\s*=\s*["']?content-type["']?[^>]*\bcontent\s*=\s*["']?[^>]*charset\s*=\s*([^\s"';>]+)"#,
    )
    .expect("meta http-equiv regex is valid");
    http_equiv
        .captures(&head)
        .and_then(|captures| captures.get(1))
        .map(|value| value.as_str().to_owned())
}

fn encoding_for_label(label: &str) -> Option<&'static Encoding> {
    let normalized = label.trim().to_ascii_lowercase();
    match normalized.as_str() {
        "utf8" | "utf-8" => Some(UTF_8),
        "euc-jp" | "euc_jp" | "eucjp" => Some(EUC_JP),
        "shift-jis" | "shift_jis" | "sjis" | "ms932" | "cp932" | "windows-31j" => Some(SHIFT_JIS),
        _ => Encoding::for_label(normalized.as_bytes()),
    }
}

fn canonical_charset_name(encoding: &'static Encoding) -> &'static str {
    if encoding == UTF_8 {
        "utf-8"
    } else if encoding == EUC_JP {
        "euc-jp"
    } else if encoding == SHIFT_JIS {
        "shift_jis"
    } else {
        encoding.name()
    }
}

fn parse_anchored_posts(html: &str) -> Vec<ParsedPost> {
    let anchor = Regex::new(r#"(?is)<a\b[^>]*\b(?:name|id)\s*=\s*["']?(\d{1,9})["']?[^>]*>"#)
        .expect("anchor regex is valid");
    let dd = Regex::new(r"(?is)<dd\b[^>]*>").expect("dd regex is valid");
    let next_dt = Regex::new(r"(?is)<dt\b[^>]*>").expect("dt regex is valid");

    let mut result = Vec::new();
    let mut last_number = 0_i64;
    for matched in anchor.captures_iter(html) {
        let Some(number_match) = matched.get(1) else {
            continue;
        };
        let requested_number = number_match.as_str().parse::<i64>().unwrap_or_default();
        let Some(anchor_match) = matched.get(0) else {
            continue;
        };
        let after_anchor = anchor_match.end();
        let Some(dd_match) = dd.find_at(html, after_anchor) else {
            continue;
        };

        // 次の dt が現れる前に dd がなければ、このアンカーは投稿のものではない。
        if let Some(dt_before_dd) = next_dt.find_at(html, after_anchor) {
            if dt_before_dd.start() < dd_match.start() {
                continue;
            }
        }
        let body_end = next_dt
            .find_at(html, dd_match.end())
            .map_or(html.len(), |next| next.start());
        let header = &html[after_anchor..dd_match.start()];
        let body = &html[dd_match.end()..body_end];
        let number = monotonic_number(requested_number, &mut last_number);
        result.push(build_post(number, header, body));
    }
    result
}

fn parse_dt_dd_fallback(html: &str) -> Vec<ParsedPost> {
    let dt = Regex::new(r"(?is)<dt\b[^>]*>").expect("dt regex is valid");
    let dd = Regex::new(r"(?is)<dd\b[^>]*>").expect("dd regex is valid");
    let number = Regex::new(r"(?s)^\s*(\d{1,9})\s*[：:]").expect("number regex is valid");
    let mut result = Vec::new();
    let mut last_number = 0_i64;

    for dt_match in dt.find_iter(html) {
        let Some(dd_match) = dd.find_at(html, dt_match.end()) else {
            continue;
        };
        if let Some(next_dt) = dt.find_at(html, dt_match.end()) {
            if next_dt.start() < dd_match.start() {
                continue;
            }
        }
        let body_end = dt
            .find_at(html, dd_match.end())
            .map_or(html.len(), |next| next.start());
        let header = &html[dt_match.end()..dd_match.start()];
        let body = &html[dd_match.end()..body_end];
        let header_text = html_to_text(header);
        let requested = number
            .captures(&header_text)
            .and_then(|value| value.get(1))
            .and_then(|value| value.as_str().parse::<i64>().ok())
            .unwrap_or_default();
        let assigned = monotonic_number(requested, &mut last_number);
        result.push(build_post(assigned, header, body));
    }
    result
}

fn monotonic_number(requested: i64, last_number: &mut i64) -> i64 {
    let assigned = if requested <= *last_number || requested <= 0 {
        *last_number + 1
    } else {
        requested
    };
    *last_number = assigned;
    assigned
}

fn build_post(number: i64, header_html: &str, body_html: &str) -> ParsedPost {
    let header = html_to_text(header_html);
    let body = html_to_text(body_html);
    let (name, trip, datetime_text, uid) = parse_header(&header);
    let email = extract_email(header_html);
    let reference = Regex::new(r"(?:>>|＞＞|＞>)\s*(\d{1,9})").expect("reference regex is valid");
    let mut references = Vec::new();
    for value in reference.captures_iter(&body) {
        if let Some(number) = value
            .get(1)
            .and_then(|number| number.as_str().parse::<i64>().ok())
        {
            if !references.contains(&number) {
                references.push(number);
            }
        }
    }

    ParsedPost {
        number,
        name,
        trip,
        email,
        datetime_text,
        uid,
        body,
        references,
    }
}

fn parse_header(
    header: &str,
) -> (
    Option<String>,
    Option<String>,
    Option<String>,
    Option<String>,
) {
    let compact = collapse_whitespace(header);
    let uid_pattern =
        Regex::new(r"(?i)\b(?:id|uid)\s*[：:]\s*([^\s]+)").expect("uid regex is valid");
    let datetime_pattern =
        Regex::new(r"\d{4}[/-]\d{1,2}[/-]\d{1,2}(?:\([^)]*\))?\s+\d{1,2}:\d{2}(?::\d{2})?")
            .expect("datetime regex is valid");
    let number_prefix =
        Regex::new(r"^\s*\d{1,9}\s*[：:]\s*").expect("number prefix regex is valid");
    let trip_pattern = Regex::new(r"[◆◇][^\s：:<>]+").expect("trip regex is valid");

    let uid = uid_pattern
        .captures(&compact)
        .and_then(|captures| captures.get(1))
        .map(|value| value.as_str().to_owned());
    let datetime_text = datetime_pattern
        .find(&compact)
        .map(|value| value.as_str().to_owned());
    let mut name_part = number_prefix.replace(&compact, "").into_owned();
    if let Some(datetime) = &datetime_text {
        if let Some(position) = name_part.find(datetime) {
            name_part.truncate(position);
        }
    }
    let trip = trip_pattern
        .find(&name_part)
        .map(|value| value.as_str().to_owned());
    if let Some(trip) = &trip {
        name_part = name_part.replacen(trip, "", 1);
    }
    let name = clean_name(&name_part);

    (name, trip, datetime_text, uid)
}

fn extract_email(header_html: &str) -> Option<String> {
    let expression =
        Regex::new(r#"(?is)href\s*=\s*["']mailto:([^"'?>\s]+)"#).expect("mailto regex is valid");
    expression
        .captures(header_html)
        .and_then(|captures| captures.get(1))
        .map(|value| html_to_text(value.as_str()))
        .filter(|value| !value.is_empty())
}

fn clean_name(value: &str) -> Option<String> {
    let leading_replies = Regex::new(r"^(?:[\s･・]*[>＞]{1,2}\s*\d+\s*(?:[：:･・]\s*)?)+")
        .expect("leading reply regex is valid");
    let separators = Regex::new(r"^[\s：:･・]+|[\s：:･・]+$").expect("separator regex is valid");
    let name = separators
        .replace_all(&leading_replies.replace(value, ""), "")
        .trim()
        .to_owned();
    (!name.is_empty()).then_some(name)
}

fn extract_title(html: &str) -> String {
    let expression =
        Regex::new(r"(?is)<title\b[^>]*>(.*?)</title\s*>").expect("title regex is valid");
    expression
        .captures(html)
        .and_then(|captures| captures.get(1))
        .map(|value| html_to_text(value.as_str()))
        .filter(|title| !title.is_empty())
        .unwrap_or_else(|| "無題のスレッド".to_owned())
}

/// script/style/noscript を除外し、br を改行へ変換してタグ・entity を処理する。
pub fn html_to_text(fragment: &str) -> String {
    let ignored =
        Regex::new(r"(?is)<(?:script|style|noscript)\b[^>]*>.*?</(?:script|style|noscript)\s*>")
            .expect("ignored element regex is valid");
    let br = Regex::new(r"(?is)<br\s*/?\s*>").expect("br regex is valid");
    let without_ignored = ignored.replace_all(fragment, "");
    let with_newlines = br.replace_all(&without_ignored, "\n");
    let dom = Html::parse_fragment(&with_newlines);
    let text = dom.root_element().text().collect::<String>();
    normalize_newlines(&text)
}

fn normalize_newlines(value: &str) -> String {
    let value = value.replace("\r\n", "\n").replace('\r', "\n");
    value
        .lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

fn collapse_whitespace(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_meta_declared_euc_jp_before_http_charset() {
        let source = "<meta charset=EUC-JP><title>テスト</title>";
        let (bytes, _, _) = EUC_JP.encode(source);
        let decoded = decode_html(&bytes, Some("utf-8"));

        assert_eq!(decoded.charset, "euc-jp");
        assert!(decoded.text.contains("テスト"));
    }

    #[test]
    fn decodes_cp932_from_http_charset() {
        let source = "<title>したらば</title>";
        let (bytes, _, _) = SHIFT_JIS.encode(source);
        let decoded = decode_html(&bytes, Some("Windows-31J"));

        assert_eq!(decoded.charset, "shift_jis");
        assert!(decoded.text.contains("したらば"));
    }

    #[test]
    fn parses_anchors_headers_and_body() {
        let html = r#"
            <html><head><title> スレッド &amp; テスト </title></head><body><dl>
            <dt><a name="1">1</a> ： <a href="mailto:sage@example.test">名無し</a> ◆trip ：2024/01/02(火) 03:04:05 ID:abc123</dt>
            <dd>一行目<br>二行目 &amp; &lt;記号&gt;<script>bad()</script><br>&gt;&gt;2 と ＞＞99</dd>
            <dt><a id="1">1</a> ： &gt;&gt;1 ： 次郎 ：2024/01/02 03:05:06 ID:def456</dt>
            <dd>返信本文</dd>
            </dl></body></html>
        "#;
        let parsed = parse_thread_html(html.as_bytes(), Some("utf-8"));

        assert_eq!(parsed.title, "スレッド & テスト");
        assert_eq!(parsed.posts.len(), 2);
        assert_eq!(parsed.posts[0].number, 1);
        assert_eq!(parsed.posts[0].name.as_deref(), Some("名無し"));
        assert_eq!(parsed.posts[0].trip.as_deref(), Some("◆trip"));
        assert_eq!(parsed.posts[0].email.as_deref(), Some("sage@example.test"));
        assert_eq!(parsed.posts[0].uid.as_deref(), Some("abc123"));
        assert_eq!(
            parsed.posts[0].body,
            "一行目\n二行目 & <記号>\n>>2 と ＞＞99"
        );
        assert_eq!(parsed.posts[0].references, vec![2, 99]);
        assert_eq!(parsed.posts[1].number, 2, "重複番号は単調に補正する");
        assert_eq!(parsed.posts[1].name.as_deref(), Some("次郎"));
    }

    #[test]
    fn falls_back_to_dt_dd_when_there_are_no_anchors() {
        let html = r#"<title>fallback</title><dl>
            <dt>4：花子：2024/02/03 04:05:06 ID:xyz</dt><dd>A<br>B</dd>
            <dt>2：次</dt><dd>C</dd>
        </dl>"#;
        let parsed = parse_thread_html(html.as_bytes(), None);

        assert_eq!(parsed.posts.len(), 2);
        assert_eq!(parsed.posts[0].number, 4);
        assert_eq!(parsed.posts[1].number, 5);
        assert_eq!(parsed.posts[0].body, "A\nB");
    }

    #[test]
    fn content_type_charset_is_extracted() {
        assert_eq!(
            charset_from_content_type(Some("text/html; charset=Shift_JIS")),
            Some("Shift_JIS".to_owned())
        );
        assert_eq!(charset_from_content_type(Some("text/html")), None);
    }
}
