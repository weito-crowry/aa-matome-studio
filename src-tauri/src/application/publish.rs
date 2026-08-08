//! SQLite のエピソードデータから静的サイトを生成する処理。
//!
//! テンプレート実行や Python runtime に依存せず、本文をすべて HTML escape してから
//! 最小限のリンクだけを組み立てる。公開ビルドは staging directory を丸ごと生成して
//! から `site/` と切り替えるため、失敗時の既存サイトを壊さない。

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, OptionalExtension};

use crate::application::AppState;
use crate::domain::{AppError, AppResult, BuildResult};
use crate::infrastructure::sqlite;

const SITE_DIRECTORY: &str = "site";
const TAB_SIZE: usize = 8;

#[derive(Debug, Clone)]
struct RenderEpisode {
    id: i64,
    seq: i64,
    title: String,
    file_name: String,
    posts: Vec<RenderPost>,
}

#[derive(Debug, Clone)]
struct RenderPost {
    id: i64,
    number: i64,
    name: Option<String>,
    trip: Option<String>,
    datetime_text: Option<String>,
    uid: Option<String>,
    body: String,
}

/// 現在のプロジェクトの正式な公開サイトを `site/` へ生成する。
pub fn publish_site(state: &AppState) -> AppResult<BuildResult> {
    let root = state.project_root()?;
    build_site(&root, false)
}

/// Open Site などから使う、切替を行わないプレビュー用の一時ビルドを生成する。
/// 戻り値の `output_path` はブラウザーで開ける完成済みディレクトリを指す。
pub fn build_preview_site(state: &AppState) -> AppResult<BuildResult> {
    let root = state.project_root()?;
    build_site(&root, true)
}

/// 正式公開先を返す。存在しない場合でも、公開先として使う正規パスを返す。
pub fn published_site_path(state: &AppState) -> AppResult<String> {
    Ok(display_path(&state.project_root()?.join(SITE_DIRECTORY)))
}

/// プロジェクトrootを直接渡せる公開API。ユースケースのテストにも使う。
pub fn build_site(project_root: &Path, preview: bool) -> AppResult<BuildResult> {
    if preview {
        return build_untracked_preview(project_root);
    }
    let output_path = project_root.join(SITE_DIRECTORY);
    let run_id = begin_build_run(project_root, &output_path)?;
    let staging = project_root.join(unique_directory_name("site-build"));

    let build_result = (|| {
        fs::create_dir(&staging)?;
        let (site_title, episodes) = load_render_data(project_root)?;
        render_site(&staging, &site_title, &episodes)?;
        activate_published_site(&staging, &output_path)?;
        let episode_count = episodes.len() as i64;
        let post_count = episodes
            .iter()
            .map(|episode| episode.posts.len() as i64)
            .sum();
        Ok((episode_count, post_count))
    })();

    match build_result {
        Ok((episode_count, post_count)) => {
            complete_build_run(project_root, run_id, None)?;
            Ok(BuildResult {
                build_run_id: run_id,
                output_path: display_path(&output_path),
                episode_count,
                post_count,
            })
        }
        Err(error) => {
            let _ = fs::remove_dir_all(&staging);
            let _ = complete_build_run(project_root, run_id, Some(&error));
            Err(error)
        }
    }
}

fn build_untracked_preview(project_root: &Path) -> AppResult<BuildResult> {
    let preview_root = std::env::temp_dir().join("aa-matome-studio-previews");
    fs::create_dir_all(&preview_root)?;
    let output_path = preview_root.join(unique_directory_name("preview"));
    fs::create_dir(&output_path)?;
    let result = (|| {
        let (site_title, episodes) = load_render_data(project_root)?;
        render_site(&output_path, &site_title, &episodes)?;
        let episode_count = episodes.len() as i64;
        let post_count = episodes
            .iter()
            .map(|episode| episode.posts.len() as i64)
            .sum();
        Ok(BuildResult {
            // Previewは公開履歴ではないためbuild_runsへ記録しない。
            build_run_id: 0,
            output_path: display_path(&output_path),
            episode_count,
            post_count,
        })
    })();
    if result.is_err() {
        let _ = fs::remove_dir_all(&output_path);
    }
    result
}

fn begin_build_run(project_root: &Path, output_path: &Path) -> AppResult<i64> {
    let connection = sqlite::open(project_root)?;
    connection.execute(
        "INSERT INTO build_runs(status, output_path) VALUES ('running', ?1)",
        [display_path(output_path)],
    )?;
    Ok(connection.last_insert_rowid())
}

fn complete_build_run(project_root: &Path, run_id: i64, error: Option<&AppError>) -> AppResult<()> {
    let connection = sqlite::open(project_root)?;
    match error {
        Some(error) => {
            connection.execute(
                "UPDATE build_runs SET status='failed', completed_at=strftime('%Y-%m-%dT%H:%M:%fZ','now'), error_text=?1 WHERE id=?2",
                params![format!("{}: {}", error.code, error.message), run_id],
            )?;
        }
        None => {
            connection.execute(
                "UPDATE build_runs SET status='succeeded', completed_at=strftime('%Y-%m-%dT%H:%M:%fZ','now'), error_text=NULL WHERE id=?1",
                [run_id],
            )?;
        }
    }
    Ok(())
}

fn load_render_data(project_root: &Path) -> AppResult<(String, Vec<RenderEpisode>)> {
    let connection = sqlite::open(project_root)?;
    let site_title = connection
        .query_row(
            "SELECT site_title FROM project_meta WHERE id=1",
            [],
            |row| row.get(0),
        )
        .optional()?
        .ok_or_else(|| {
            AppError::new("project_meta_missing", "プロジェクト情報が見つかりません。")
        })?;
    let mut raw_episodes = Vec::new();
    {
        let mut statement =
            connection.prepare("SELECT id, seq, title, slug FROM episodes ORDER BY seq, id")?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, i64>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, String>(3)?,
            ))
        })?;
        for row in rows {
            raw_episodes.push(row?);
        }
    }

    let mut used_file_stems = HashSet::new();
    let mut episodes = Vec::new();
    for (id, seq, title, slug) in raw_episodes {
        let file_stem = unique_file_stem(&slug, seq, &mut used_file_stems);
        let posts = load_episode_posts(&connection, id)?;
        episodes.push(RenderEpisode {
            id,
            seq,
            title,
            file_name: format!("{file_stem}.html"),
            posts,
        });
    }
    Ok((site_title, episodes))
}

fn load_episode_posts(
    connection: &rusqlite::Connection,
    episode_id: i64,
) -> AppResult<Vec<RenderPost>> {
    let mut statement = connection.prepare(
        "SELECT p.id, p.number, p.name, p.trip, p.datetime_text, p.uid, p.body, ep.edits_json
         FROM episode_posts ep
         JOIN posts p ON p.id=ep.post_id
         WHERE ep.episode_id=?1 AND ep.include=1
         ORDER BY ep.is_header DESC, ep.display_order ASC, p.id ASC",
    )?;
    let posts = statement
        .query_map([episode_id], |row| {
            let mut post = RenderPost {
                id: row.get(0)?,
                number: row.get(1)?,
                name: row.get(2)?,
                trip: row.get(3)?,
                datetime_text: row.get(4)?,
                uid: row.get(5)?,
                body: row.get(6)?,
            };
            let edits_json: String = row.get(7)?;
            apply_post_edits(&mut post, &edits_json);
            Ok(post)
        })?
        .collect::<Result<Vec<_>, _>>()?;
    Ok(posts)
}

fn apply_post_edits(post: &mut RenderPost, edits_json: &str) {
    let Ok(edits) = serde_json::from_str::<serde_json::Value>(edits_json) else {
        return;
    };
    let Some(edits) = edits.as_object() else {
        return;
    };
    if let Some(body) = edits.get("body").and_then(serde_json::Value::as_str) {
        post.body = body.to_owned();
    }
    apply_optional_edit(&mut post.name, edits.get("name"));
    apply_optional_edit(&mut post.trip, edits.get("trip"));
    apply_optional_edit(
        &mut post.datetime_text,
        edits.get("datetime_text").or_else(|| edits.get("datetime")),
    );
    apply_optional_edit(&mut post.uid, edits.get("uid"));
}

fn apply_optional_edit(target: &mut Option<String>, edit: Option<&serde_json::Value>) {
    match edit {
        Some(serde_json::Value::String(value)) => *target = Some(value.clone()),
        Some(serde_json::Value::Null) => *target = None,
        _ => {}
    }
}

fn render_site(output: &Path, site_title: &str, episodes: &[RenderEpisode]) -> AppResult<()> {
    fs::create_dir_all(output.join("assets"))?;
    fs::write(output.join("assets/style.css"), SITE_CSS)?;
    fs::write(
        output.join("index.html"),
        render_index(site_title, episodes),
    )?;

    for (index, episode) in episodes.iter().enumerate() {
        let previous = index.checked_sub(1).and_then(|index| episodes.get(index));
        let next = episodes.get(index + 1);
        fs::write(
            output.join(&episode.file_name),
            render_episode_page(site_title, episodes, episode, previous, next),
        )?;
    }
    Ok(())
}

fn render_index(site_title: &str, episodes: &[RenderEpisode]) -> String {
    let mut body = String::from("<main class=\"wrapper\"><h1>");
    body.push_str(&escape_html(site_title));
    body.push_str("</h1><p class=\"muted\">エピソード一覧</p><ol class=\"episode-list\">");
    for episode in episodes {
        body.push_str("<li><a href=\"");
        body.push_str(&escape_attr(&episode.file_name));
        body.push_str("\"><span class=\"episode-seq\">#");
        body.push_str(&episode.seq.to_string());
        body.push_str("</span> ");
        body.push_str(&escape_html(&episode.title));
        body.push_str("</a> <span class=\"muted\">");
        body.push_str(&episode.posts.len().to_string());
        body.push_str(" 件</span></li>");
    }
    body.push_str("</ol></main>");
    html_document(site_title, &body, "assets/style.css")
}

fn render_episode_page(
    site_title: &str,
    all_episodes: &[RenderEpisode],
    episode: &RenderEpisode,
    previous: Option<&RenderEpisode>,
    next: Option<&RenderEpisode>,
) -> String {
    let mut body =
        String::from("<main class=\"wrapper\"><p><a href=\"index.html\">目次へ戻る</a></p><h1>");
    body.push_str(&escape_html(&episode.title));
    body.push_str("</h1>");
    body.push_str(&render_navigation(previous, next));
    body.push_str("<div class=\"layout\"><section class=\"posts\">");
    body.push_str(&render_posts(&episode.posts));
    body.push_str("</section><aside class=\"toc\"><h2>エピソード</h2><ol>");
    for item in all_episodes {
        body.push_str("<li");
        if item.id == episode.id {
            body.push_str(" class=\"current\"");
        }
        body.push_str("><a href=\"");
        body.push_str(&escape_attr(&item.file_name));
        body.push_str("\">#");
        body.push_str(&item.seq.to_string());
        body.push(' ');
        body.push_str(&escape_html(&item.title));
        body.push_str("</a></li>");
    }
    body.push_str("</ol></aside></div>");
    body.push_str(&render_navigation(previous, next));
    body.push_str("</main>");
    html_document(
        &format!("{} - {}", episode.title, site_title),
        &body,
        "assets/style.css",
    )
}

fn render_navigation(previous: Option<&RenderEpisode>, next: Option<&RenderEpisode>) -> String {
    let mut navigation = String::from("<nav class=\"navigation\">");
    match previous {
        Some(previous) => {
            navigation.push_str("<a href=\"");
            navigation.push_str(&escape_attr(&previous.file_name));
            navigation.push_str("\">&larr; 前の話</a>");
        }
        None => navigation.push_str("<span>最初の話</span>"),
    }
    match next {
        Some(next) => {
            navigation.push_str("<a href=\"");
            navigation.push_str(&escape_attr(&next.file_name));
            navigation.push_str("\">次の話 &rarr;</a>");
        }
        None => navigation.push_str("<span>最後の話</span>"),
    }
    navigation.push_str("</nav>");
    navigation
}

fn render_posts(posts: &[RenderPost]) -> String {
    let destinations = same_episode_destinations(posts);
    let mut html = String::new();
    for post in posts {
        html.push_str("<article class=\"post\" id=\"post-");
        html.push_str(&post.id.to_string());
        html.push_str("\"><header><span class=\"number\">");
        html.push_str(&post.number.to_string());
        html.push_str("</span><span class=\"name\">");
        html.push_str(&escape_html(
            post.name.as_deref().unwrap_or("どこかの名無しさん"),
        ));
        html.push_str("</span>");
        if let Some(trip) = post.trip.as_deref().filter(|value| !value.is_empty()) {
            html.push_str(" <span class=\"trip\">");
            html.push_str(&escape_html(trip));
            html.push_str("</span>");
        }
        if let Some(datetime) = post
            .datetime_text
            .as_deref()
            .filter(|value| !value.is_empty())
        {
            html.push_str(" <span class=\"meta\">");
            html.push_str(&escape_html(datetime));
            html.push_str("</span>");
        }
        if let Some(uid) = post.uid.as_deref().filter(|value| !value.is_empty()) {
            html.push_str(" <span class=\"meta\">ID:");
            html.push_str(&escape_html(uid));
            html.push_str("</span>");
        }
        html.push_str("</header><pre class=\"aa\">");
        html.push_str(&link_aa_body(&normalize_aa(&post.body), &destinations));
        html.push_str("</pre></article>");
    }
    html
}

/// 同一エピソードに番号が一意に存在する時だけ `>>N` のリンク先にする。
fn same_episode_destinations(posts: &[RenderPost]) -> HashMap<i64, i64> {
    let mut occurrences = BTreeMap::<i64, Vec<i64>>::new();
    for post in posts {
        occurrences.entry(post.number).or_default().push(post.id);
    }
    occurrences
        .into_iter()
        .filter_map(|(number, ids)| (ids.len() == 1).then(|| (number, ids[0])))
        .collect()
}

fn link_aa_body(body: &str, destinations: &HashMap<i64, i64>) -> String {
    let mut output = String::new();
    let mut offset = 0_usize;
    while let Some(relative) = body[offset..].find(">>") {
        let marker_start = offset + relative;
        let digits_start = marker_start + 2;
        let digits_end = body[digits_start..]
            .char_indices()
            .take_while(|(_, character)| character.is_ascii_digit())
            .last()
            .map(|(index, character)| digits_start + index + character.len_utf8())
            .unwrap_or(digits_start);
        if digits_end == digits_start {
            output.push_str(&escape_html(&body[offset..digits_start]));
            offset = digits_start;
            continue;
        }
        output.push_str(&escape_html(&body[offset..marker_start]));
        let number_text = &body[digits_start..digits_end];
        let number = number_text.parse::<i64>().ok();
        if let Some(destination) = number.and_then(|number| destinations.get(&number)) {
            output.push_str("<a class=\"anchor\" href=\"#post-");
            output.push_str(&destination.to_string());
            output.push_str("\">&gt;&gt;");
            output.push_str(number_text);
            output.push_str("</a>");
        } else {
            output.push_str("&gt;&gt;");
            output.push_str(&escape_html(number_text));
        }
        offset = digits_end;
    }
    output.push_str(&escape_html(&body[offset..]));
    output
}

/// AA の横幅を壊す制御文字・NBSPを取り除き、タブを8桁で展開する。
pub fn normalize_aa(value: &str) -> String {
    let normalized = value
        .replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\u{00a0}', " ");
    let mut output = String::with_capacity(normalized.len());
    let mut column = 0_usize;
    for character in normalized.chars() {
        if matches!(
            character,
            '\u{200b}' | '\u{200c}' | '\u{200d}' | '\u{2060}' | '\u{feff}'
        ) {
            continue;
        }
        match character {
            '\t' => {
                let spaces = TAB_SIZE - (column % TAB_SIZE);
                output.push_str(&" ".repeat(spaces));
                column += spaces;
            }
            '\n' => {
                output.push('\n');
                column = 0;
            }
            _ => {
                output.push(character);
                column += 1;
            }
        }
    }
    output
}

fn html_document(title: &str, body: &str, stylesheet_path: &str) -> String {
    format!(
        "<!doctype html><html lang=\"ja\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><title>{}</title><link rel=\"stylesheet\" href=\"{}\"></head><body>{}</body></html>\n",
        escape_html(title),
        escape_attr(stylesheet_path),
        body
    )
}

fn escape_html(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => output.push_str("&amp;"),
            '<' => output.push_str("&lt;"),
            '>' => output.push_str("&gt;"),
            '"' => output.push_str("&quot;"),
            '\'' => output.push_str("&#39;"),
            _ => output.push(character),
        }
    }
    output
}

fn escape_attr(value: &str) -> String {
    escape_html(value)
}

fn unique_file_stem(slug: &str, sequence: i64, used: &mut HashSet<String>) -> String {
    let base = slug.to_owned();
    let base = if base.is_empty() {
        format!("episode-{sequence:03}")
    } else {
        base
    };
    let mut candidate = base.clone();
    let mut suffix = 2_i64;
    while !used.insert(candidate.clone()) {
        candidate = format!("{base}-{suffix}");
        suffix += 1;
    }
    candidate
}

fn unique_directory_name(prefix: &str) -> String {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!(".{prefix}-{}-{nonce}", std::process::id())
}

fn activate_published_site(staging: &Path, output: &Path) -> AppResult<()> {
    let backup = output.with_file_name(unique_directory_name("site-backup"));
    let had_existing_site = output.exists();
    if had_existing_site {
        fs::rename(output, &backup).map_err(|error| {
            AppError::with_details(
                "site_backup_failed",
                "既存サイトを退避できませんでした。",
                error.to_string(),
            )
        })?;
    }
    match fs::rename(staging, output) {
        Ok(()) => {
            if had_existing_site {
                // 公開自体は完了している。退避ディレクトリを消せない場合も、新サイトを
                // 失敗扱いにせず、次回の手動回収ができるよう残す。
                let _ = remove_path(&backup);
            }
            Ok(())
        }
        Err(error) => {
            if had_existing_site {
                if let Err(restore_error) = fs::rename(&backup, output) {
                    return Err(AppError::with_details(
                        "site_restore_failed",
                        "新サイトへの切替と旧サイトの復元に失敗しました。退避先は保持されています。",
                        format!(
                            "activate: {error}; restore: {restore_error}; backup: {}",
                            backup.display()
                        ),
                    ));
                }
            }
            Err(AppError::with_details(
                "site_activate_failed",
                "新しい静的サイトへ切り替えられませんでした。",
                error.to_string(),
            ))
        }
    }
}

fn remove_path(path: &Path) -> AppResult<()> {
    if path.is_dir() {
        fs::remove_dir_all(path)?;
    } else if path.exists() {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn display_path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

const SITE_CSS: &str = r#"@charset "utf-8";
:root { color-scheme: light; --line:#d9d9df; --muted:#666; --link:#135fc1; }
* { box-sizing: border-box; }
body { margin:0; color:#171717; background:#fff; font-family:system-ui, sans-serif; }
.wrapper { max-width:1280px; margin:0 auto; padding:20px; }
a { color:var(--link); text-decoration:none; } a:hover { text-decoration:underline; }
.muted, .meta { color:var(--muted); font-size:.9em; }
.episode-list li, .toc li { margin:.45rem 0; }
.episode-seq, .number { font-weight:700; }
.navigation { display:flex; justify-content:space-between; gap:1rem; margin:1rem 0; }
.layout { display:grid; grid-template-columns:minmax(0, 1fr) minmax(220px, 300px); gap:24px; align-items:start; }
.posts { border:1px solid var(--line); }
.post { padding:12px; border-bottom:1px solid var(--line); border-left:3px solid #ddd; }
.post:last-child { border-bottom:0; }
.post header { margin-bottom:8px; overflow-wrap:anywhere; }
.name { color:#0755a7; }.trip { color:#167b24; font-weight:700; }
pre.aa { margin:0; white-space:pre; overflow:auto; tab-size:8; line-height:1.2; letter-spacing:0; font-family:"Saitamaar","IPA Mona Gothic","MS PGothic","Noto Sans Mono CJK JP",monospace; font-variant-ligatures:none; }
.toc { position:sticky; top:12px; border:1px solid var(--line); padding:12px; }.toc h2 { font-size:1rem; margin-top:0; }.toc .current { font-weight:700; }
@media (max-width:800px) { .wrapper { padding:12px; }.layout { grid-template-columns:1fr; }.toc { position:static; } }
"#;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_aa_without_changing_line_structure() {
        assert_eq!(normalize_aa("a\r\n\u{00a0}\tB\u{200b}"), "a\n        B");
    }

    #[test]
    fn links_only_unique_same_episode_references_after_escaping() {
        let posts = vec![
            RenderPost {
                id: 10,
                number: 1,
                name: None,
                trip: None,
                datetime_text: None,
                uid: None,
                body: String::new(),
            },
            RenderPost {
                id: 11,
                number: 2,
                name: None,
                trip: None,
                datetime_text: None,
                uid: None,
                body: String::new(),
            },
            RenderPost {
                id: 12,
                number: 2,
                name: None,
                trip: None,
                datetime_text: None,
                uid: None,
                body: String::new(),
            },
        ];
        let linked = link_aa_body("<tag> >>1 >>2", &same_episode_destinations(&posts));
        assert!(linked.contains("&lt;tag&gt;"));
        assert!(linked.contains("href=\"#post-10\""));
        assert!(linked.ends_with("&gt;&gt;2"));
    }

    #[test]
    fn build_excludes_hidden_posts_and_places_headers_first() {
        let temporary = tempfile::tempdir().expect("tempdir");
        let root = temporary.path();
        fs::create_dir_all(root.join("site")).expect("site");
        let connection = sqlite::open(root).expect("database");
        connection
            .execute(
                "INSERT INTO project_meta(id, name, site_title) VALUES (1, 'p', '題名')",
                [],
            )
            .expect("meta");
        connection
            .execute(
                "INSERT INTO threads(title, display_order) VALUES ('t', 1)",
                [],
            )
            .expect("thread");
        connection
            .execute(
                "INSERT INTO posts(thread_id, number, body) VALUES (1, 1, '通常')",
                [],
            )
            .expect("post 1");
        connection
            .execute(
                "INSERT INTO posts(thread_id, number, body) VALUES (1, 2, 'ヘッダー')",
                [],
            )
            .expect("post 2");
        connection
            .execute(
                "INSERT INTO posts(thread_id, number, body) VALUES (1, 3, '非表示')",
                [],
            )
            .expect("post 3");
        connection
            .execute(
                "INSERT INTO episodes(seq, title, slug) VALUES (1, '第一話', 'one')",
                [],
            )
            .expect("episode");
        connection
            .execute("INSERT INTO episode_posts(episode_id, post_id, display_order, include, is_header, origin, edits_json) VALUES (1, 1, 2, 1, 0, 'manual', '{\"body\":\"編集済み\"}'), (1, 2, 9, 1, 1, 'manual', '{}'), (1, 3, 1, 0, 1, 'manual', '{}')", [])
            .expect("episode posts");

        let result = build_site(root, false).expect("build");
        assert_eq!(result.episode_count, 1);
        assert_eq!(result.post_count, 2);
        let page = fs::read_to_string(root.join("site/one.html")).expect("page");
        assert!(page.find("ヘッダー").expect("header") < page.find("編集済み").expect("edited"));
        assert!(!page.contains("通常"));
        assert!(!page.contains("非表示"));

        let runs_before: i64 = connection
            .query_row("SELECT COUNT(*) FROM build_runs", [], |row| row.get(0))
            .expect("build runs");
        let preview = build_site(root, true).expect("preview");
        let runs_after: i64 = connection
            .query_row("SELECT COUNT(*) FROM build_runs", [], |row| row.get(0))
            .expect("build runs after preview");
        assert_eq!(preview.build_run_id, 0);
        assert_eq!(runs_before, runs_after);
        assert!(!root.join("previews").exists());
        fs::remove_dir_all(preview.output_path).expect("remove preview fixture");
    }
}
