//! 取得元の管理、HTML ダウンロード、およびスレッド取り込みのユースケース。

use std::collections::{BTreeMap, HashSet};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Component, Path, PathBuf};
use std::time::Duration;

use regex::{Regex, RegexBuilder};
use reqwest::header::CONTENT_TYPE;
use rusqlite::{params, Connection, OptionalExtension, Transaction};
use scraper::{Html, Selector};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use url::Url;

use crate::application::AppState;
use crate::domain::{AppError, AppResult, SourceDocumentSummary, SourceIndex};
use crate::infrastructure::{parser, sqlite};

pub const DEFAULT_USER_AGENT: &str = concat!(
    "aa-matome-studio/0.1 (+https://github.com/weito-crowry/aa-matome-studio; ",
    "respectful archival downloader)"
);
const MAX_HTML_BYTES: usize = 32 * 1024 * 1024;

/// 取得元を作成・更新するための IPC 用 DTO。
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceIndexInput {
    pub id: Option<i64>,
    pub url: String,
    pub same_domain: bool,
    pub include_url_pattern: Option<String>,
    pub exclude_url_pattern: Option<String>,
    pub include_text_pattern: Option<String>,
    pub exclude_text_pattern: Option<String>,
    pub ignore_case_text: bool,
    pub max_links: Option<i64>,
    pub delay_ms: i64,
}

/// ダウンロード実行時だけに指定する設定。
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceDownloadInput {
    pub source_index_id: i64,
    pub user_agent: Option<String>,
    /// true の場合、正常に取得した HTML をこの実行中に SQLite へ取り込む。
    pub ingest_after_download: bool,
}

/// 索引ページのリンクを、保存済みの絞り込み条件で確認するための DTO。
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourcePreviewInput {
    pub source_index_id: i64,
    pub user_agent: Option<String>,
}

/// ダウンロード前プレビューで返すリンク。JSON では `anchorText` となる。
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceLinkPreview {
    pub url: String,
    pub anchor_text: String,
}

/// UI へ逐次通知できる進捗情報。コールバックを Tauri event に橋渡しできる。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceProgress {
    pub phase: String,
    pub current: i64,
    pub total: Option<i64>,
    pub url: Option<String>,
    pub message: String,
}

/// 1 URL のダウンロード結果。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceFetchOutcome {
    pub source_document_id: i64,
    pub url: String,
    pub anchor_text: String,
    pub http_status: Option<i64>,
    pub is_html: bool,
    pub saved_relative_path: Option<String>,
    pub error_text: Option<String>,
}

/// 1 ドキュメントを SQLite に反映した件数。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceIngestResult {
    pub source_document_id: i64,
    pub thread_id: i64,
    pub posts: i64,
    pub references: i64,
}

/// 1 回のリンク収集・ダウンロード実行の集計。
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceDownloadResult {
    pub source_index_id: i64,
    pub index_http_status: i64,
    pub discovered_links: i64,
    pub selected_links: i64,
    pub fetched_html: i64,
    pub failed_or_skipped: i64,
    pub fetches: Vec<SourceFetchOutcome>,
    pub ingests: Vec<SourceIngestResult>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LinkCandidate {
    url: String,
    anchor_text: String,
}

#[derive(Debug)]
struct CapturedFetch {
    http_status: Option<i64>,
    content_type: Option<String>,
    charset: Option<String>,
    byte_length: i64,
    relative_path: Option<String>,
    sha256: Option<String>,
    is_html: bool,
    error_text: Option<String>,
}

/// 取得元を作成または更新する。正規表現は保存前に検証する。
pub fn save_source_index(state: &AppState, input: SourceIndexInput) -> AppResult<SourceIndex> {
    validate_source_index_input(&input)?;
    let root = state.project_root()?;
    let connection = sqlite::open(&root)?;
    let existing_id = if input.id.is_none() {
        connection
            .query_row(
                "SELECT id FROM source_indexes WHERE url=?1 ORDER BY id LIMIT 1",
                [input.url.trim()],
                |row| row.get(0),
            )
            .optional()?
    } else {
        None
    };
    let id = match input.id.or(existing_id) {
        Some(id) => {
            let changed = connection.execute(
                "UPDATE source_indexes
                 SET url=?1, same_domain=?2, include_url_pattern=?3, exclude_url_pattern=?4,
                     include_text_pattern=?5, exclude_text_pattern=?6, ignore_case_text=?7,
                     max_links=?8, delay_ms=?9,
                     updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
                 WHERE id=?10",
                params![
                    input.url.trim(),
                    bool_to_i64(input.same_domain),
                    optional_trimmed(&input.include_url_pattern),
                    optional_trimmed(&input.exclude_url_pattern),
                    optional_trimmed(&input.include_text_pattern),
                    optional_trimmed(&input.exclude_text_pattern),
                    bool_to_i64(input.ignore_case_text),
                    input.max_links,
                    input.delay_ms,
                    id,
                ],
            )?;
            if changed != 1 {
                return Err(AppError::new(
                    "source_index_not_found",
                    "更新対象の取得元が見つかりません。",
                ));
            }
            id
        }
        None => {
            connection.execute(
                "INSERT INTO source_indexes(
                    url, same_domain, include_url_pattern, exclude_url_pattern,
                    include_text_pattern, exclude_text_pattern, ignore_case_text, max_links, delay_ms
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
                params![
                    input.url.trim(),
                    bool_to_i64(input.same_domain),
                    optional_trimmed(&input.include_url_pattern),
                    optional_trimmed(&input.exclude_url_pattern),
                    optional_trimmed(&input.include_text_pattern),
                    optional_trimmed(&input.exclude_text_pattern),
                    bool_to_i64(input.ignore_case_text),
                    input.max_links,
                    input.delay_ms,
                ],
            )?;
            connection.last_insert_rowid()
        }
    };
    load_source_index(&connection, id)
}

pub fn list_source_indexes(state: &AppState) -> AppResult<Vec<SourceIndex>> {
    let root = state.project_root()?;
    let connection = sqlite::open(&root)?;
    let mut statement = connection.prepare(
        "SELECT id, url, same_domain, include_url_pattern, exclude_url_pattern,
                include_text_pattern, exclude_text_pattern, ignore_case_text, max_links, delay_ms
         FROM source_indexes ORDER BY id",
    )?;
    let indexes = statement
        .query_map([], source_index_from_row)?
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::from);
    indexes
}

pub fn delete_source_index(state: &AppState, source_index_id: i64) -> AppResult<()> {
    let root = state.project_root()?;
    let connection = sqlite::open(&root)?;
    let changed =
        connection.execute("DELETE FROM source_indexes WHERE id=?1", [source_index_id])?;
    if changed != 1 {
        return Err(AppError::new(
            "source_index_not_found",
            "削除対象の取得元が見つかりません。",
        ));
    }
    Ok(())
}

pub fn list_source_documents(
    state: &AppState,
    source_index_id: i64,
) -> AppResult<Vec<SourceDocumentSummary>> {
    let root = state.project_root()?;
    let connection = sqlite::open(&root)?;
    let mut statement = connection.prepare(
        "SELECT d.id, d.url, d.anchor_text, d.latest_fetch_id, f.http_status, f.fetched_at, f.error_text
         FROM source_documents d
         LEFT JOIN source_fetches f ON f.id=d.latest_fetch_id
         WHERE d.source_index_id=?1
         ORDER BY d.id",
    )?;
    let documents = statement
        .query_map([source_index_id], |row| {
            Ok(SourceDocumentSummary {
                id: row.get(0)?,
                url: row.get(1)?,
                anchor_text: row.get(2)?,
                latest_fetch_id: row.get(3)?,
                http_status: row.get(4)?,
                fetched_at: row.get(5)?,
                error_text: row.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::from);
    documents
}

/// 取得元をまたいで全ドキュメントを返す。初期表示用に ID 順を固定する。
pub fn list_all_source_documents(state: &AppState) -> AppResult<Vec<SourceDocumentSummary>> {
    let root = state.project_root()?;
    let connection = sqlite::open(&root)?;
    let mut statement = connection.prepare(
        "SELECT d.id, d.url, d.anchor_text, d.latest_fetch_id, f.http_status, f.fetched_at, f.error_text
         FROM source_documents d
         LEFT JOIN source_fetches f ON f.id=d.latest_fetch_id
         ORDER BY d.source_index_id, d.id",
    )?;
    let documents = statement
        .query_map([], |row| {
            Ok(SourceDocumentSummary {
                id: row.get(0)?,
                url: row.get(1)?,
                anchor_text: row.get(2)?,
                latest_fetch_id: row.get(3)?,
                http_status: row.get(4)?,
                fetched_at: row.get(5)?,
                error_text: row.get(6)?,
            })
        })?
        .collect::<Result<Vec<_>, _>>()
        .map_err(AppError::from);
    documents
}

/// 索引ページを取得し、ダウンロード対象となるリンクだけを返す。
///
/// raw ファイル・source_documents・source_fetches には書き込まないため、UI の
/// プレビューを何度実行してもプロジェクトの状態は変わらない。
pub async fn preview_source_links(
    state: &AppState,
    input: SourcePreviewInput,
) -> AppResult<Vec<SourceLinkPreview>> {
    let root = state.project_root()?;
    let source_index = {
        let connection = sqlite::open(&root)?;
        load_source_index(&connection, input.source_index_id)?
    };
    let user_agent = input
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_USER_AGENT);
    let client = build_http_client(user_agent)?;
    preview_source_index(&client, &source_index).await
}

/// 未保存の入力をプレビューする。プレビュー操作だけではDBを変更しない。
pub async fn preview_source_configuration(
    state: &AppState,
    input: SourceIndexInput,
) -> AppResult<Vec<SourceLinkPreview>> {
    state.project_root()?;
    validate_source_index_input(&input)?;
    let source_index = SourceIndex {
        id: input.id.unwrap_or(0),
        url: input.url.trim().to_owned(),
        same_domain: input.same_domain,
        include_url_pattern: optional_trimmed(&input.include_url_pattern).map(str::to_owned),
        exclude_url_pattern: optional_trimmed(&input.exclude_url_pattern).map(str::to_owned),
        include_text_pattern: optional_trimmed(&input.include_text_pattern).map(str::to_owned),
        exclude_text_pattern: optional_trimmed(&input.exclude_text_pattern).map(str::to_owned),
        ignore_case_text: input.ignore_case_text,
        max_links: input.max_links,
        delay_ms: input.delay_ms,
    };
    let client = build_http_client(DEFAULT_USER_AGENT)?;
    preview_source_index(&client, &source_index).await
}

async fn preview_source_index(
    client: &reqwest::Client,
    source_index: &SourceIndex,
) -> AppResult<Vec<SourceLinkPreview>> {
    let (base_url, html, _) = fetch_index_html(client, source_index).await?;
    filter_links(
        extract_index_links(&base_url, &html)?,
        source_index,
        &base_url,
    )
    .map(|links| {
        links
            .into_iter()
            .map(|link| SourceLinkPreview {
                url: link.url,
                anchor_text: link.anchor_text,
            })
            .collect()
    })
}

/// リンク収集とダウンロードを実行する。進捗通知が不要な呼び出し向け。
pub async fn download_source_index(
    state: &AppState,
    input: SourceDownloadInput,
) -> AppResult<SourceDownloadResult> {
    download_source_index_with_progress(state, input, |_| {}).await
}

/// リンク収集とダウンロードを実行する。
///
/// `progress` は Tauri の event emit 等を注入できるようにしており、HTTP や SQLite
/// には依存しない。各リンクの失敗は結果として記録して次のリンクを継続する。
pub async fn download_source_index_with_progress<F>(
    state: &AppState,
    input: SourceDownloadInput,
    mut progress: F,
) -> AppResult<SourceDownloadResult>
where
    F: FnMut(&SourceProgress),
{
    let root = state.project_root()?;
    let source_index = {
        let connection = sqlite::open(&root)?;
        load_source_index(&connection, input.source_index_id)?
    };
    let user_agent = input
        .user_agent
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .unwrap_or(DEFAULT_USER_AGENT);
    let client = build_http_client(user_agent)?;

    progress(&SourceProgress {
        phase: "index".to_owned(),
        current: 0,
        total: None,
        url: Some(source_index.url.clone()),
        message: "索引ページを取得しています。".to_owned(),
    });
    let (final_index_url, index_html, index_status) =
        fetch_index_html(&client, &source_index).await?;
    let discovered = extract_index_links(&final_index_url, &index_html)?;
    let selected = filter_links(discovered.clone(), &source_index, &final_index_url)?;

    progress(&SourceProgress {
        phase: "links_found".to_owned(),
        current: 0,
        total: Some(selected.len() as i64),
        url: Some(final_index_url.to_string()),
        message: format!("{} 件のリンクを取得対象にしました。", selected.len()),
    });

    let mut outcomes = Vec::with_capacity(selected.len());
    for (position, link) in selected.iter().enumerate() {
        if position > 0 && source_index.delay_ms > 0 {
            tokio::time::sleep(Duration::from_millis(source_index.delay_ms as u64)).await;
        }
        progress(&SourceProgress {
            phase: "fetch".to_owned(),
            current: position as i64 + 1,
            total: Some(selected.len() as i64),
            url: Some(link.url.clone()),
            message: "ページを取得しています。".to_owned(),
        });

        let captured = capture_document(&client, &root, &link.url).await;
        let source_document_id = record_source_fetch(&root, source_index.id, link, &captured)?;
        outcomes.push(SourceFetchOutcome {
            source_document_id,
            url: link.url.clone(),
            anchor_text: link.anchor_text.clone(),
            http_status: captured.http_status,
            is_html: captured.is_html,
            saved_relative_path: captured.relative_path.clone(),
            error_text: captured.error_text.clone(),
        });
    }

    let mut ingests = Vec::new();
    if input.ingest_after_download {
        for outcome in outcomes
            .iter()
            .filter(|outcome| outcome.is_html && outcome.error_text.is_none())
        {
            progress(&SourceProgress {
                phase: "ingest".to_owned(),
                current: ingests.len() as i64 + 1,
                total: Some(outcomes.len() as i64),
                url: Some(outcome.url.clone()),
                message: "取得済み HTML を取り込んでいます。".to_owned(),
            });
            match ingest_source_document(state, outcome.source_document_id) {
                Ok(result) => ingests.push(result),
                Err(error) => {
                    // 取得記録は残っているため、他のドキュメントを阻害せず後で再実行できる。
                    progress(&SourceProgress {
                        phase: "ingest_error".to_owned(),
                        current: ingests.len() as i64 + 1,
                        total: Some(outcomes.len() as i64),
                        url: Some(outcome.url.clone()),
                        message: error.message,
                    });
                }
            }
        }
    }

    let fetched_html = outcomes
        .iter()
        .filter(|outcome| outcome.is_html && outcome.error_text.is_none())
        .count() as i64;
    let failed_or_skipped = outcomes.len() as i64 - fetched_html;
    Ok(SourceDownloadResult {
        source_index_id: source_index.id,
        index_http_status: index_status,
        discovered_links: discovered.len() as i64,
        selected_links: selected.len() as i64,
        fetched_html,
        failed_or_skipped,
        fetches: outcomes,
        ingests,
    })
}

/// 最新の生 HTML から 1 ドキュメントを取り込む。
pub fn ingest_source_document(
    state: &AppState,
    source_document_id: i64,
) -> AppResult<SourceIngestResult> {
    let root = state.project_root()?;
    let mut connection = sqlite::open(&root)?;
    ingest_source_document_with_connection(&mut connection, &root, source_document_id)
}

/// 指定取得元の、最新取得に成功している HTML を全件取り込む。
pub fn ingest_source_index(
    state: &AppState,
    source_index_id: i64,
) -> AppResult<Vec<SourceIngestResult>> {
    let root = state.project_root()?;
    let connection = sqlite::open(&root)?;
    let mut statement = connection.prepare(
        "SELECT d.id
         FROM source_documents d
         JOIN source_fetches f ON f.id=d.latest_fetch_id
         WHERE d.source_index_id=?1 AND f.error_text IS NULL AND f.relative_path IS NOT NULL
         ORDER BY d.id",
    )?;
    let document_ids = statement
        .query_map([source_index_id], |row| row.get::<_, i64>(0))?
        .collect::<Result<Vec<_>, _>>()?;
    drop(statement);
    drop(connection);

    let mut results = Vec::with_capacity(document_ids.len());
    for document_id in document_ids {
        results.push(ingest_source_document(state, document_id)?);
    }
    Ok(results)
}

/// 解析済みスレッドを取り込む。テストや将来のファイル import でも再利用できる。
pub fn ingest_parsed_thread(
    connection: &mut Connection,
    source_document_id: i64,
    parsed: &parser::ParsedThread,
) -> AppResult<SourceIngestResult> {
    let transaction = connection.transaction()?;
    let thread_id = upsert_thread(&transaction, source_document_id, &parsed.title)?;
    transaction.execute(
        "UPDATE posts
         SET source_present=0, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE thread_id=?1",
        [thread_id],
    )?;

    for post in &parsed.posts {
        transaction.execute(
            "INSERT INTO posts(
                thread_id, number, name, trip, email, datetime_text, uid, body, source_present
             ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1)
             ON CONFLICT(thread_id, number) DO UPDATE SET
                name=excluded.name, trip=excluded.trip, email=excluded.email,
                datetime_text=excluded.datetime_text, uid=excluded.uid, body=excluded.body,
                source_present=1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')",
            params![
                thread_id,
                post.number,
                post.name,
                post.trip,
                post.email,
                post.datetime_text,
                post.uid,
                post.body,
            ],
        )?;
    }

    let id_by_number = post_ids_by_number(&transaction, thread_id)?;
    transaction.execute(
        "DELETE FROM post_references
         WHERE src_post_id IN (SELECT id FROM posts WHERE thread_id=?1)",
        [thread_id],
    )?;
    let mut reference_count = 0_i64;
    for post in &parsed.posts {
        let Some(src_post_id) = id_by_number.get(&post.number) else {
            continue;
        };
        for reference_number in &post.references {
            transaction.execute(
                "INSERT INTO post_references(src_post_id, reference_number, dst_post_id)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(src_post_id, reference_number) DO UPDATE SET dst_post_id=excluded.dst_post_id",
                params![src_post_id, reference_number, id_by_number.get(reference_number)],
            )?;
            reference_count += 1;
        }
    }
    transaction.commit()?;

    Ok(SourceIngestResult {
        source_document_id,
        thread_id,
        posts: parsed.posts.len() as i64,
        references: reference_count,
    })
}

fn ingest_source_document_with_connection(
    connection: &mut Connection,
    root: &Path,
    source_document_id: i64,
) -> AppResult<SourceIngestResult> {
    let row = connection
        .query_row(
            "SELECT f.relative_path, f.charset, f.sha256
             FROM source_documents d
             JOIN source_fetches f ON f.id=d.latest_fetch_id
             WHERE d.id=?1 AND f.error_text IS NULL AND f.relative_path IS NOT NULL",
            [source_document_id],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| {
            AppError::new(
                "source_document_not_downloaded",
                "取り込み可能な HTML の取得履歴が見つかりません。",
            )
        })?;
    let raw_path = project_relative_path(root, &row.0)?;
    let bytes = fs::read(raw_path)?;
    let actual_sha256 = hex::encode(Sha256::digest(&bytes));
    if actual_sha256 != row.2 {
        return Err(AppError::with_details(
            "raw_integrity_failed",
            "生 HTML の整合性検証に失敗しました。",
            format!("expected={}, actual={actual_sha256}", row.2),
        ));
    }
    let parsed = parser::parse_thread_html(&bytes, row.1.as_deref());
    if parsed.posts.is_empty() {
        return Err(AppError::new(
            "thread_posts_not_found",
            "HTML 内に取り込み可能な投稿が見つかりません。",
        ));
    }
    ingest_parsed_thread(connection, source_document_id, &parsed)
}

/// 索引ページを取得して、文字コードを考慮した HTML を返す。
/// ダウンロード実行とプレビューが同一の成功判定・HTML 判定を使うための共通部。
async fn fetch_index_html(
    client: &reqwest::Client,
    source_index: &SourceIndex,
) -> AppResult<(Url, String, i64)> {
    let response = client
        .get(&source_index.url)
        .send()
        .await
        .map_err(|error| {
            AppError::with_details(
                "source_index_fetch_failed",
                "索引ページを取得できませんでした。",
                error.to_string(),
            )
        })?;
    let status = i64::from(response.status().as_u16());
    if !response.status().is_success() {
        return Err(AppError::with_details(
            "source_index_http_error",
            "索引ページの取得に失敗しました。",
            format!("HTTP {status}: {}", source_index.url),
        ));
    }
    let content_type = header_value(&response, CONTENT_TYPE);
    let final_url = response.url().clone();
    let bytes = read_bounded_body(response, "source_index_body_failed").await?;
    if !is_html(&content_type, &bytes) {
        return Err(AppError::new(
            "source_index_not_html",
            "索引ページが HTML ではありません。",
        ));
    }
    let http_charset = parser::charset_from_content_type(content_type.as_deref());
    let decoded = parser::decode_html(&bytes, http_charset.as_deref());
    Ok((final_url, decoded.text, status))
}

async fn capture_document(client: &reqwest::Client, root: &Path, url: &str) -> CapturedFetch {
    let response = match client.get(url).send().await {
        Ok(response) => response,
        Err(error) => {
            return CapturedFetch {
                http_status: None,
                content_type: None,
                charset: None,
                byte_length: 0,
                relative_path: None,
                sha256: None,
                is_html: false,
                error_text: Some(error.to_string()),
            };
        }
    };
    let status = i64::from(response.status().as_u16());
    let success = response.status().is_success();
    let content_type = header_value(&response, CONTENT_TYPE);
    let bytes = match read_bounded_body(response, "source_document_body_failed").await {
        Ok(bytes) => bytes,
        Err(error) => {
            return CapturedFetch {
                http_status: Some(status),
                content_type,
                charset: None,
                byte_length: 0,
                relative_path: None,
                sha256: None,
                is_html: false,
                error_text: Some(error.to_string()),
            };
        }
    };
    let is_html_document = success && is_html(&content_type, &bytes);
    let http_charset = parser::charset_from_content_type(content_type.as_deref());
    if !success {
        return CapturedFetch {
            http_status: Some(status),
            content_type,
            charset: http_charset,
            byte_length: bytes.len() as i64,
            relative_path: None,
            sha256: None,
            is_html: false,
            error_text: Some(format!("HTTP {status}")),
        };
    }
    if !is_html_document {
        return CapturedFetch {
            http_status: Some(status),
            content_type,
            charset: http_charset,
            byte_length: bytes.len() as i64,
            relative_path: None,
            sha256: None,
            is_html: false,
            error_text: Some("HTML ではない Content-Type または本文です。".to_owned()),
        };
    }

    let decoded = parser::decode_html(&bytes, http_charset.as_deref());
    match write_content_addressed(root, &bytes) {
        Ok((relative_path, sha256)) => CapturedFetch {
            http_status: Some(status),
            content_type,
            charset: Some(decoded.charset),
            byte_length: bytes.len() as i64,
            relative_path: Some(relative_path),
            sha256: Some(sha256),
            is_html: true,
            error_text: None,
        },
        Err(error) => CapturedFetch {
            http_status: Some(status),
            content_type,
            charset: Some(decoded.charset),
            byte_length: bytes.len() as i64,
            relative_path: None,
            sha256: None,
            is_html: false,
            error_text: Some(error.to_string()),
        },
    }
}

fn record_source_fetch(
    root: &Path,
    source_index_id: i64,
    link: &LinkCandidate,
    captured: &CapturedFetch,
) -> AppResult<i64> {
    let mut connection = sqlite::open(root)?;
    let transaction = connection.transaction()?;
    let source_document_id = upsert_source_document(&transaction, source_index_id, link)?;
    transaction.execute(
        "INSERT INTO source_fetches(
            source_document_id, relative_path, sha256, http_status, content_type, charset,
            byte_length, error_text
         ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        params![
            source_document_id,
            captured.relative_path,
            captured.sha256,
            captured.http_status,
            captured.content_type,
            captured.charset,
            captured.byte_length,
            captured.error_text,
        ],
    )?;
    let fetch_id = transaction.last_insert_rowid();
    transaction.execute(
        "UPDATE source_documents
         SET latest_fetch_id=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id=?2",
        params![fetch_id, source_document_id],
    )?;
    transaction.commit()?;
    Ok(source_document_id)
}

fn upsert_source_document(
    transaction: &Transaction<'_>,
    source_index_id: i64,
    link: &LinkCandidate,
) -> AppResult<i64> {
    transaction.execute(
        "INSERT INTO source_documents(source_index_id, url, anchor_text)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(url) DO UPDATE SET
            source_index_id=excluded.source_index_id, anchor_text=excluded.anchor_text,
            updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')",
        params![source_index_id, link.url, link.anchor_text],
    )?;
    transaction
        .query_row(
            "SELECT id FROM source_documents WHERE url=?1",
            [&link.url],
            |row| row.get(0),
        )
        .map_err(AppError::from)
}

fn upsert_thread(
    transaction: &Transaction<'_>,
    source_document_id: i64,
    title: &str,
) -> AppResult<i64> {
    let display_order = transaction.query_row(
        "SELECT COALESCE(MAX(display_order), 0) + 1 FROM threads",
        [],
        |row| row.get::<_, i64>(0),
    )?;
    transaction.execute(
        "INSERT INTO threads(source_document_id, title, display_order)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(source_document_id) DO UPDATE SET
            title=excluded.title, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')",
        params![source_document_id, title, display_order],
    )?;
    transaction
        .query_row(
            "SELECT id FROM threads WHERE source_document_id=?1",
            [source_document_id],
            |row| row.get(0),
        )
        .map_err(AppError::from)
}

fn post_ids_by_number(
    transaction: &Transaction<'_>,
    thread_id: i64,
) -> AppResult<BTreeMap<i64, i64>> {
    let mut statement = transaction.prepare("SELECT number, id FROM posts WHERE thread_id=?1")?;
    let post_ids = statement
        .query_map([thread_id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?))
        })?
        .collect::<Result<BTreeMap<_, _>, _>>()
        .map_err(AppError::from);
    post_ids
}

fn extract_index_links(base_url: &Url, html: &str) -> AppResult<Vec<LinkCandidate>> {
    let selector = Selector::parse("a[href]").map_err(|error| {
        AppError::with_details(
            "html_selector_failed",
            "リンク抽出用の HTML セレクターを準備できませんでした。",
            error.to_string(),
        )
    })?;
    let document = Html::parse_document(html);
    let mut seen = HashSet::new();
    let mut links = Vec::new();
    for anchor in document.select(&selector) {
        let Some(href) = anchor.value().attr("href").map(str::trim) else {
            continue;
        };
        if href.is_empty()
            || href.starts_with('#')
            || href.to_ascii_lowercase().starts_with("javascript:")
        {
            continue;
        }
        let Ok(resolved) = base_url.join(href) else {
            continue;
        };
        if !matches!(resolved.scheme(), "http" | "https") {
            continue;
        }
        let url = resolved.to_string();
        if !seen.insert(url.clone()) {
            continue;
        }
        let anchor_text = anchor
            .text()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .collect::<Vec<_>>()
            .join(" ");
        links.push(LinkCandidate { url, anchor_text });
    }
    Ok(links)
}

fn filter_links(
    links: Vec<LinkCandidate>,
    source_index: &SourceIndex,
    base_url: &Url,
) -> AppResult<Vec<LinkCandidate>> {
    let include_url = compile_optional_regex(source_index.include_url_pattern.as_deref(), false)?;
    let exclude_url = compile_optional_regex(source_index.exclude_url_pattern.as_deref(), false)?;
    let include_text = compile_optional_regex(
        source_index.include_text_pattern.as_deref(),
        source_index.ignore_case_text,
    )?;
    let exclude_text = compile_optional_regex(
        source_index.exclude_text_pattern.as_deref(),
        source_index.ignore_case_text,
    )?;
    let base_host = base_url.host_str().map(str::to_ascii_lowercase);
    let mut selected = Vec::new();
    for link in links {
        let parsed = Url::parse(&link.url).map_err(|error| {
            AppError::with_details(
                "source_url_invalid",
                "リンク URL が不正です。",
                error.to_string(),
            )
        })?;
        if source_index.same_domain && parsed.host_str().map(str::to_ascii_lowercase) != base_host {
            continue;
        }
        if !matches_required(&include_url, &link.url)
            || matches_excluded(&exclude_url, &link.url)
            || !matches_required(&include_text, &link.anchor_text)
            || matches_excluded(&exclude_text, &link.anchor_text)
        {
            continue;
        }
        selected.push(link);
        if source_index
            .max_links
            .is_some_and(|maximum| selected.len() as i64 >= maximum)
        {
            break;
        }
    }
    Ok(selected)
}

fn compile_optional_regex(
    pattern: Option<&str>,
    case_insensitive: bool,
) -> AppResult<Option<Regex>> {
    let Some(pattern) = pattern.map(str::trim).filter(|value| !value.is_empty()) else {
        return Ok(None);
    };
    RegexBuilder::new(pattern)
        .case_insensitive(case_insensitive)
        .build()
        .map(Some)
        .map_err(|error| {
            AppError::with_details(
                "invalid_source_pattern",
                "リンク絞り込み用の正規表現が不正です。",
                error.to_string(),
            )
        })
}

fn matches_required(pattern: &Option<Regex>, value: &str) -> bool {
    pattern
        .as_ref()
        .is_none_or(|pattern| pattern.is_match(value))
}

fn matches_excluded(pattern: &Option<Regex>, value: &str) -> bool {
    pattern
        .as_ref()
        .is_some_and(|pattern| pattern.is_match(value))
}

fn validate_source_index_input(input: &SourceIndexInput) -> AppResult<()> {
    let parsed = Url::parse(input.url.trim()).map_err(|error| {
        AppError::with_details(
            "invalid_source_url",
            "取得元 URL が不正です。",
            error.to_string(),
        )
    })?;
    if !matches!(parsed.scheme(), "http" | "https") || parsed.host_str().is_none() {
        return Err(AppError::new(
            "invalid_source_url",
            "取得元 URL には http または https の完全な URL を指定してください。",
        ));
    }
    if input.max_links.is_some_and(|maximum| maximum <= 0) {
        return Err(AppError::new(
            "invalid_max_links",
            "最大リンク数は 1 以上で指定してください。",
        ));
    }
    if input.delay_ms < 0 {
        return Err(AppError::new(
            "invalid_delay_ms",
            "待機時間は 0 ミリ秒以上で指定してください。",
        ));
    }
    compile_optional_regex(input.include_url_pattern.as_deref(), false)?;
    compile_optional_regex(input.exclude_url_pattern.as_deref(), false)?;
    compile_optional_regex(
        input.include_text_pattern.as_deref(),
        input.ignore_case_text,
    )?;
    compile_optional_regex(
        input.exclude_text_pattern.as_deref(),
        input.ignore_case_text,
    )?;
    Ok(())
}

fn load_source_index(connection: &Connection, id: i64) -> AppResult<SourceIndex> {
    connection
        .query_row(
            "SELECT id, url, same_domain, include_url_pattern, exclude_url_pattern,
                    include_text_pattern, exclude_text_pattern, ignore_case_text, max_links, delay_ms
             FROM source_indexes WHERE id=?1",
            [id],
            source_index_from_row,
        )
        .optional()?
        .ok_or_else(|| AppError::new("source_index_not_found", "取得元が見つかりません。"))
}

fn source_index_from_row(row: &rusqlite::Row<'_>) -> rusqlite::Result<SourceIndex> {
    Ok(SourceIndex {
        id: row.get(0)?,
        url: row.get(1)?,
        same_domain: row.get::<_, i64>(2)? != 0,
        include_url_pattern: row.get(3)?,
        exclude_url_pattern: row.get(4)?,
        include_text_pattern: row.get(5)?,
        exclude_text_pattern: row.get(6)?,
        ignore_case_text: row.get::<_, i64>(7)? != 0,
        max_links: row.get(8)?,
        delay_ms: row.get(9)?,
    })
}

fn write_content_addressed(root: &Path, bytes: &[u8]) -> AppResult<(String, String)> {
    let sha256 = hex::encode(Sha256::digest(bytes));
    let relative_path = format!("raw/objects/{sha256}.html");
    let path = project_relative_path(root, &relative_path)?;
    if path.exists() {
        let existing = fs::read(&path)?;
        if hex::encode(Sha256::digest(&existing)) != sha256 {
            return Err(AppError::new(
                "raw_integrity_failed",
                "同じハッシュ名の生 HTML が破損しています。",
            ));
        }
    } else {
        fs::create_dir_all(path.parent().ok_or_else(|| {
            AppError::new("raw_path_invalid", "生 HTML の保存先を作成できません。")
        })?)?;
        match OpenOptions::new().write(true).create_new(true).open(&path) {
            Ok(mut file) => file.write_all(bytes)?,
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(AppError::from(error)),
        }
    }
    Ok((relative_path, sha256))
}

fn build_http_client(user_agent: &str) -> AppResult<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(user_agent)
        // 別ホストへの迂回を含む予期しないリダイレクトを取得しない。
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .map_err(|error| {
            AppError::with_details(
                "http_client_failed",
                "HTTP クライアントを初期化できませんでした。",
                error.to_string(),
            )
        })
}

async fn read_bounded_body(
    mut response: reqwest::Response,
    error_code: &'static str,
) -> AppResult<Vec<u8>> {
    if response
        .content_length()
        .is_some_and(|length| length > MAX_HTML_BYTES as u64)
    {
        return Err(AppError::new(
            "source_body_too_large",
            "HTML が許容サイズ（32 MiB）を超えています。",
        ));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.map_err(|error| {
        AppError::with_details(
            error_code,
            "HTTP レスポンス本文を読み取れませんでした。",
            error.to_string(),
        )
    })? {
        if bytes.len().saturating_add(chunk.len()) > MAX_HTML_BYTES {
            return Err(AppError::new(
                "source_body_too_large",
                "HTML が許容サイズ（32 MiB）を超えています。",
            ));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}

fn project_relative_path(root: &Path, relative_path: &str) -> AppResult<PathBuf> {
    let relative = Path::new(relative_path);
    if relative.components().any(|component| {
        matches!(
            component,
            Component::ParentDir | Component::RootDir | Component::Prefix(_)
        )
    }) {
        return Err(AppError::new(
            "raw_path_invalid",
            "プロジェクト外を指す生 HTML パスは使用できません。",
        ));
    }
    Ok(root.join(relative))
}

fn header_value(
    response: &reqwest::Response,
    header: reqwest::header::HeaderName,
) -> Option<String> {
    response
        .headers()
        .get(header)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned)
}

fn is_html(content_type: &Option<String>, bytes: &[u8]) -> bool {
    let content_type_is_html = content_type.as_deref().is_some_and(|value| {
        let value = value.to_ascii_lowercase();
        value.contains("text/html") || value.contains("application/xhtml+xml")
    });
    if content_type_is_html {
        return true;
    }
    let prefix = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
    let prefix = prefix.trim_start_matches(|character: char| {
        matches!(character, '\u{feff}' | ' ' | '\r' | '\n' | '\t')
    });
    prefix.starts_with("<!doctype html")
        || prefix.starts_with("<html")
        || prefix.starts_with("<?xml")
        || prefix.starts_with("<head")
}

fn optional_trimmed(value: &Option<String>) -> Option<&str> {
    value
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}

fn bool_to_i64(value: bool) -> i64 {
    i64::from(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::sqlite::open_in_memory;

    fn source_index() -> SourceIndex {
        SourceIndex {
            id: 1,
            url: "https://example.test/index/list.html".to_owned(),
            same_domain: true,
            include_url_pattern: Some(r"/thread/".to_owned()),
            exclude_url_pattern: Some("skip".to_owned()),
            include_text_pattern: Some("話".to_owned()),
            exclude_text_pattern: None,
            ignore_case_text: false,
            max_links: Some(2),
            delay_ms: 0,
        }
    }

    #[test]
    fn resolves_deduplicates_and_filters_index_links_in_order() {
        let base = Url::parse("https://example.test/index/list.html").expect("base URL");
        let html = r#"
            <a href="../thread/1">第一話</a><a href="../thread/1">重複</a>
            <a href="/thread/skip">第二話</a><a href="https://other.test/thread/3">第三話</a>
            <a href="/thread/4">第四話</a><a href="javascript:void(0)">無視</a>
        "#;
        let discovered = extract_index_links(&base, html).expect("extract links");
        let selected = filter_links(discovered, &source_index(), &base).expect("filter links");

        assert_eq!(selected.len(), 2);
        assert_eq!(selected[0].url, "https://example.test/thread/1");
        assert_eq!(selected[0].anchor_text, "第一話");
        assert_eq!(selected[1].url, "https://example.test/thread/4");
    }

    #[test]
    fn validates_source_index_inputs() {
        let invalid = SourceIndexInput {
            id: None,
            url: "file:///tmp/a.html".to_owned(),
            same_domain: false,
            include_url_pattern: Some("[".to_owned()),
            exclude_url_pattern: None,
            include_text_pattern: None,
            exclude_text_pattern: None,
            ignore_case_text: false,
            max_links: Some(0),
            delay_ms: -1,
        };
        assert_eq!(
            validate_source_index_input(&invalid)
                .expect_err("invalid URL should be rejected")
                .code,
            "invalid_source_url"
        );
    }

    #[test]
    fn stores_html_using_sha256_content_addressing() {
        let temporary = tempfile::tempdir().expect("temporary directory");
        let first =
            write_content_addressed(temporary.path(), b"<html>a</html>").expect("write CAS");
        let second =
            write_content_addressed(temporary.path(), b"<html>a</html>").expect("write CAS again");

        assert_eq!(first, second);
        assert!(temporary.path().join(&first.0).is_file());
        assert!(first.0.ends_with(".html"));

        fs::write(temporary.path().join(&first.0), b"corrupt").expect("corrupt fixture");
        assert_eq!(
            write_content_addressed(temporary.path(), b"<html>a</html>")
                .expect_err("corrupted CAS object must be rejected")
                .code,
            "raw_integrity_failed"
        );
    }

    #[test]
    fn ingest_preserves_post_ids_marks_missing_posts_and_keeps_unresolved_references() {
        let mut connection = open_in_memory().expect("in-memory database");
        connection
            .execute(
                "INSERT INTO source_documents(url, anchor_text) VALUES ('https://example.test/1', '')",
                [],
            )
            .expect("source document");
        let source_document_id = connection.last_insert_rowid();
        let first = parser::ParsedThread {
            title: "一回目".to_owned(),
            charset: "utf-8".to_owned(),
            posts: vec![
                parser::ParsedPost {
                    number: 1,
                    name: Some("A".to_owned()),
                    trip: None,
                    email: None,
                    datetime_text: None,
                    uid: None,
                    body: ">>2 >>99".to_owned(),
                    references: vec![2, 99],
                },
                parser::ParsedPost {
                    number: 2,
                    name: Some("B".to_owned()),
                    trip: None,
                    email: None,
                    datetime_text: None,
                    uid: None,
                    body: "本文".to_owned(),
                    references: vec![],
                },
            ],
        };
        let result = ingest_parsed_thread(&mut connection, source_document_id, &first)
            .expect("first ingest");
        let original_post_id: i64 = connection
            .query_row(
                "SELECT id FROM posts WHERE thread_id=?1 AND number=1",
                [result.thread_id],
                |row| row.get(0),
            )
            .expect("post ID");

        let second = parser::ParsedThread {
            title: "二回目".to_owned(),
            charset: "utf-8".to_owned(),
            posts: vec![parser::ParsedPost {
                number: 1,
                name: Some("更新".to_owned()),
                trip: None,
                email: None,
                datetime_text: None,
                uid: None,
                body: ">>2 >>99".to_owned(),
                references: vec![2, 99],
            }],
        };
        ingest_parsed_thread(&mut connection, source_document_id, &second).expect("second ingest");

        let current_post_id: i64 = connection
            .query_row(
                "SELECT id FROM posts WHERE thread_id=?1 AND number=1",
                [result.thread_id],
                |row| row.get(0),
            )
            .expect("post ID after update");
        let missing_present: i64 = connection
            .query_row(
                "SELECT source_present FROM posts WHERE thread_id=?1 AND number=2",
                [result.thread_id],
                |row| row.get(0),
            )
            .expect("missing post remains");
        let unresolved_destination: Option<i64> = connection
            .query_row(
                "SELECT dst_post_id FROM post_references WHERE src_post_id=?1 AND reference_number=99",
                [current_post_id],
                |row| row.get(0),
            )
            .expect("unresolved reference remains");
        let stale_destination: Option<i64> = connection
            .query_row(
                "SELECT dst_post_id FROM post_references WHERE src_post_id=?1 AND reference_number=2",
                [current_post_id],
                |row| row.get(0),
            )
            .expect("reference to old post remains resolvable");

        assert_eq!(current_post_id, original_post_id);
        assert_eq!(missing_present, 0);
        assert_eq!(unresolved_destination, None);
        assert!(stale_destination.is_some());
    }

    #[test]
    fn detects_html_by_content_type_or_document_prefix() {
        assert!(is_html(
            &Some("text/html; charset=utf-8".to_owned()),
            b"not markup"
        ));
        assert!(is_html(&None, b" \n<!DOCTYPE html><html>"));
        assert!(!is_html(&Some("image/png".to_owned()), b"PNG"));
    }
}
