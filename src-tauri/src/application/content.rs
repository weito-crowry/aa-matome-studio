//! スレッド・投稿・エピソードを扱うユースケース。
//!
//! このモジュールは Tauri のコマンド境界に依存しない。コマンドは公開されている
//! request DTO をそのまま受け取り、ここで公開する関数へ委譲するだけにする。

use std::collections::HashSet;

use rusqlite::{params, Connection, OptionalExtension, Transaction, TransactionBehavior};
use serde::{Deserialize, Serialize};

use crate::application::AppState;
use crate::domain::{
    AppError, AppResult, EpisodePostView, EpisodeSummary, Page, PostView, ThreadSummary,
};
use crate::infrastructure::sqlite;

const DEFAULT_POST_PAGE_LIMIT: i64 = 100;
const MAX_POST_PAGE_LIMIT: i64 = 200;

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ThreadListRequest {
    /// 空白だけの値はフィルターなしとして扱う。
    pub title_filter: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ThreadReorderRequest {
    /// グローバルなスレッド順。すべてのスレッドIDをちょうど一度ずつ含める。
    pub ordered_ids: Vec<i64>,
    /// フィルター表示中の並べ替えを事故なく拒否するための表示コンテキスト。
    #[serde(default)]
    pub title_filter: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PostListRequest {
    pub thread_id: i64,
    /// 本文・名前・UID・投稿番号を対象にする部分一致検索。
    #[serde(default)]
    pub query: Option<String>,
    #[serde(default)]
    pub offset: Option<i64>,
    #[serde(default)]
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeCreateRequest {
    /// 未指定時は既存の最大 seq + 1。
    #[serde(default)]
    pub seq: Option<i64>,
    pub title: String,
    /// 未指定時は `ep-001` の形式で生成する。一度生成した slug は seq 変更で変えない。
    #[serde(default)]
    pub slug: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeUpdateRequest {
    pub id: i64,
    #[serde(default)]
    pub seq: Option<i64>,
    #[serde(default)]
    pub title: Option<String>,
    /// 明示指定された場合だけ変更する。seq の変更だけでは slug を再生成しない。
    #[serde(default)]
    pub slug: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeReorderRequest {
    /// 現在存在する全エピソードIDを、表示したい順に一度ずつ含める。
    pub ordered_ids: Vec<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeRangeCreateRequest {
    pub episode_id: i64,
    pub start_post_id: i64,
    pub end_post_id: i64,
}

/// エピソードの新規作成と、最初の投稿範囲の展開を一つのトランザクションで行う。
#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeFromRangeCreateRequest {
    #[serde(default)]
    pub seq: Option<i64>,
    pub title: String,
    #[serde(default)]
    pub slug: Option<String>,
    pub start_post_id: i64,
    pub end_post_id: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeRangeDeleteRequest {
    pub episode_id: i64,
    pub start_post_id: i64,
    pub end_post_id: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeSourcePostAddRequest {
    pub episode_id: i64,
    pub post_id: i64,
    #[serde(default)]
    pub include: Option<bool>,
    #[serde(default)]
    pub is_header: Option<bool>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodePostDeleteRequest {
    pub episode_id: i64,
    pub post_id: i64,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodePostListRequest {
    pub episode_id: i64,
    #[serde(default)]
    pub offset: Option<i64>,
    #[serde(default)]
    pub limit: Option<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodePostReorderRequest {
    pub episode_id: i64,
    /// 現在表示しているページ内の投稿IDを、表示したい順に一度ずつ含める。
    pub ordered_post_ids: Vec<i64>,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodePostUpdateRequest {
    pub episode_id: i64,
    pub post_id: i64,
    #[serde(default)]
    pub include: Option<bool>,
    #[serde(default)]
    pub is_header: Option<bool>,
    /// JSON object だけを受け付ける。未指定なら既存の編集情報を保持する。
    #[serde(default)]
    pub edits_json: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum EpisodePostBulkField {
    /// `posts.uid` に対する完全一致。
    Uid,
    /// `posts.name` に対する大文字小文字を区別しない部分一致。
    Name,
}

#[derive(Debug, Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum EpisodePostBulkScope {
    /// `episode_id` が必須。
    Current,
    /// すべてのエピソード内投稿を対象にする。
    All,
}

#[derive(Debug, Clone, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BulkEpisodePostUpdateRequest {
    pub scope: EpisodePostBulkScope,
    #[serde(default)]
    pub episode_id: Option<i64>,
    pub field: EpisodePostBulkField,
    pub query: String,
    /// true は表示に含める、false は除外する。
    pub include: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeRangeView {
    pub episode_id: i64,
    pub start_post_id: i64,
    pub end_post_id: i64,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeRangeMaterialization {
    pub episode_id: i64,
    pub start_post_id: i64,
    pub end_post_id: i64,
    /// 新たに作られた `episode_posts` の件数。既存の手動追加等は上書きしない。
    pub materialized_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeFromRangeCreateResult {
    pub episode: EpisodeSummary,
    pub range: EpisodeRangeMaterialization,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BulkEpisodePostUpdateResult {
    pub matched: i64,
    pub changed: i64,
}

/// タイトルの部分一致でスレッドを取得する。空白フィルターはフィルターなし。
pub fn list_threads(state: &AppState, request: ThreadListRequest) -> AppResult<Vec<ThreadSummary>> {
    let connection = open_current_connection(state)?;
    list_threads_connection(&connection, request.title_filter.as_deref())
}

/// フィルターなしの全体順を更新する。
pub fn reorder_threads(
    state: &AppState,
    request: ThreadReorderRequest,
) -> AppResult<Vec<ThreadSummary>> {
    let mut connection = open_current_connection(state)?;
    reorder_threads_connection(&mut connection, request)?;
    list_threads_connection(&connection, None)
}

/// 1スレッドの投稿を、上限付きのページングと部分一致検索で取得する。
pub fn list_posts(state: &AppState, request: PostListRequest) -> AppResult<Page<PostView>> {
    let connection = open_current_connection(state)?;
    list_posts_connection(&connection, request)
}

pub fn list_episodes(state: &AppState) -> AppResult<Vec<EpisodeSummary>> {
    let connection = open_current_connection(state)?;
    list_episodes_connection(&connection)
}

pub fn create_episode(
    state: &AppState,
    request: EpisodeCreateRequest,
) -> AppResult<EpisodeSummary> {
    let mut connection = open_current_connection(state)?;
    create_episode_connection(&mut connection, request)
}

pub fn update_episode(
    state: &AppState,
    request: EpisodeUpdateRequest,
) -> AppResult<EpisodeSummary> {
    let mut connection = open_current_connection(state)?;
    update_episode_connection(&mut connection, request)
}

pub fn delete_episode(state: &AppState, episode_id: i64) -> AppResult<()> {
    let connection = open_current_connection(state)?;
    let changed = connection.execute("DELETE FROM episodes WHERE id=?1", [episode_id])?;
    if changed != 1 {
        return Err(episode_not_found(episode_id));
    }
    Ok(())
}

/// seq を 1 始まりの連番に再採番する。slug は一切変更しない。
pub fn reorder_episodes(
    state: &AppState,
    request: EpisodeReorderRequest,
) -> AppResult<Vec<EpisodeSummary>> {
    let mut connection = open_current_connection(state)?;
    reorder_episodes_connection(&mut connection, request)?;
    list_episodes_connection(&connection)
}

pub fn list_episode_ranges(state: &AppState, episode_id: i64) -> AppResult<Vec<EpisodeRangeView>> {
    let connection = open_current_connection(state)?;
    ensure_episode_exists(&connection, episode_id)?;
    list_episode_ranges_connection(&connection, episode_id)
}

/// 投稿のグローバル順（threads.display_order, thread id, posts.number）で閉区間を展開する。
///
/// `episode_ranges` に出所を記録し、既に追加済みの手動投稿・legacy 投稿は変更せずに
/// `origin='range'` の投稿だけを materialize する。
pub fn create_episode_range(
    state: &AppState,
    request: EpisodeRangeCreateRequest,
) -> AppResult<EpisodeRangeMaterialization> {
    let mut connection = open_current_connection(state)?;
    create_episode_range_connection(&mut connection, request)
}

/// 新規エピソードと最初の投稿範囲を原子的に作成する。
///
/// 範囲の妥当性検証や materialize に失敗した場合、空のエピソードを残さない。
pub fn create_episode_from_range(
    state: &AppState,
    request: EpisodeFromRangeCreateRequest,
) -> AppResult<EpisodeFromRangeCreateResult> {
    let mut connection = open_current_connection(state)?;
    create_episode_from_range_connection(&mut connection, request)
}

/// 範囲の定義だけを削除する。materialize 済み投稿はスナップショットとして残す。
pub fn delete_episode_range(state: &AppState, request: EpisodeRangeDeleteRequest) -> AppResult<()> {
    let connection = open_current_connection(state)?;
    let changed = connection.execute(
        "DELETE FROM episode_ranges WHERE episode_id=?1 AND start_post_id=?2 AND end_post_id=?3",
        params![
            request.episode_id,
            request.start_post_id,
            request.end_post_id
        ],
    )?;
    if changed != 1 {
        return Err(AppError::new(
            "episode_range_not_found",
            "指定された投稿範囲が見つかりません。",
        ));
    }
    Ok(())
}

/// 範囲由来ではない、任意の元投稿をエピソードへ手動追加する。
pub fn add_episode_source_post(
    state: &AppState,
    request: EpisodeSourcePostAddRequest,
) -> AppResult<EpisodePostView> {
    let mut connection = open_current_connection(state)?;
    add_episode_source_post_connection(&mut connection, request)
}

/// `add_episode_source_post` の短い別名。コマンド層での利用を許容する。
pub fn add_episode_post(
    state: &AppState,
    request: EpisodeSourcePostAddRequest,
) -> AppResult<EpisodePostView> {
    add_episode_source_post(state, request)
}

pub fn delete_episode_post(state: &AppState, request: EpisodePostDeleteRequest) -> AppResult<()> {
    let connection = open_current_connection(state)?;
    let changed = connection.execute(
        "DELETE FROM episode_posts WHERE episode_id=?1 AND post_id=?2",
        params![request.episode_id, request.post_id],
    )?;
    if changed != 1 {
        return Err(episode_post_not_found(request.episode_id, request.post_id));
    }
    Ok(())
}

pub fn list_episode_posts(
    state: &AppState,
    request: EpisodePostListRequest,
) -> AppResult<Page<EpisodePostView>> {
    let connection = open_current_connection(state)?;
    ensure_episode_exists(&connection, request.episode_id)?;
    list_episode_posts_page_connection(&connection, request)
}

pub fn reorder_episode_posts(
    state: &AppState,
    request: EpisodePostReorderRequest,
) -> AppResult<()> {
    let mut connection = open_current_connection(state)?;
    reorder_episode_posts_connection(&mut connection, request)
}

pub fn update_episode_post(
    state: &AppState,
    request: EpisodePostUpdateRequest,
) -> AppResult<EpisodePostView> {
    let mut connection = open_current_connection(state)?;
    update_episode_post_connection(&mut connection, request)
}

pub fn bulk_update_episode_posts(
    state: &AppState,
    request: BulkEpisodePostUpdateRequest,
) -> AppResult<BulkEpisodePostUpdateResult> {
    let mut connection = open_current_connection(state)?;
    bulk_update_episode_posts_connection(&mut connection, request)
}

fn open_current_connection(state: &AppState) -> AppResult<Connection> {
    sqlite::open(&state.project_root()?)
}

fn list_threads_connection(
    connection: &Connection,
    title_filter: Option<&str>,
) -> AppResult<Vec<ThreadSummary>> {
    let filter = normalized_optional(title_filter);
    let sql = "
        SELECT t.id, t.title, t.display_order, COUNT(p.id) AS post_count
        FROM threads AS t
        LEFT JOIN posts AS p ON p.thread_id=t.id
        WHERE (?1 IS NULL OR instr(t.title, ?1) > 0)
        GROUP BY t.id, t.title, t.display_order
        ORDER BY t.display_order ASC, t.id ASC
    ";
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map([filter], |row| {
        Ok(ThreadSummary {
            id: row.get(0)?,
            title: row.get(1)?,
            display_order: row.get(2)?,
            post_count: row.get(3)?,
        })
    })?;
    collect_rows(rows)
}

fn reorder_threads_connection(
    connection: &mut Connection,
    request: ThreadReorderRequest,
) -> AppResult<()> {
    if normalized_optional(request.title_filter.as_deref()).is_some() {
        return Err(AppError::new(
            "thread_reorder_filtered",
            "タイトルで絞り込み中はスレッドを並べ替えできません。絞り込みを解除してください。",
        ));
    }
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let existing_ids = ordered_ids(
        &transaction,
        "SELECT id FROM threads ORDER BY display_order, id",
    )?;
    validate_complete_order(&existing_ids, &request.ordered_ids, "スレッド")?;
    apply_thread_order(&transaction, &request.ordered_ids)?;
    transaction.commit()?;
    Ok(())
}

fn list_posts_connection(
    connection: &Connection,
    request: PostListRequest,
) -> AppResult<Page<PostView>> {
    ensure_thread_exists(connection, request.thread_id)?;
    let offset = request.offset.unwrap_or(0);
    if offset < 0 {
        return Err(AppError::new(
            "invalid_page_offset",
            "投稿一覧の開始位置は 0 以上で指定してください。",
        ));
    }
    let requested_limit = request.limit.unwrap_or(DEFAULT_POST_PAGE_LIMIT);
    if requested_limit <= 0 {
        return Err(AppError::new(
            "invalid_page_limit",
            "投稿一覧の件数は 1 以上で指定してください。",
        ));
    }
    let limit = requested_limit.min(MAX_POST_PAGE_LIMIT);
    let query = normalized_optional(request.query.as_deref());
    let where_sql = "
        p.thread_id=?1
        AND (
            ?2 IS NULL
            OR instr(p.body, ?2) > 0
            OR instr(COALESCE(p.name, ''), ?2) > 0
            OR instr(COALESCE(p.uid, ''), ?2) > 0
            OR instr(CAST(p.number AS TEXT), ?2) > 0
        )
    ";
    let count_sql = format!("SELECT COUNT(*) FROM posts AS p WHERE {where_sql}");
    let total = connection.query_row(&count_sql, params![request.thread_id, query], |row| {
        row.get(0)
    })?;
    let page_sql = format!(
        "
        SELECT p.id, p.thread_id, p.number, p.name, p.trip, p.email, p.datetime_text,
               p.uid, p.body, p.source_present
        FROM posts AS p
        WHERE {where_sql}
        ORDER BY p.number ASC, p.id ASC
        LIMIT ?3 OFFSET ?4
        "
    );
    let mut statement = connection.prepare(&page_sql)?;
    let rows = statement.query_map(
        params![request.thread_id, query, limit, offset],
        row_to_post_view,
    )?;
    Ok(Page {
        items: collect_rows(rows)?,
        total,
        offset,
        limit,
    })
}

fn list_episodes_connection(connection: &Connection) -> AppResult<Vec<EpisodeSummary>> {
    let sql = "
        SELECT e.id, e.seq, e.title, e.slug,
               COUNT(ep.post_id) AS post_count,
               COALESCE(SUM(CASE WHEN ep.include=1 THEN 1 ELSE 0 END), 0) AS included_count
        FROM episodes AS e
        LEFT JOIN episode_posts AS ep ON ep.episode_id=e.id
        GROUP BY e.id, e.seq, e.title, e.slug
        ORDER BY e.seq ASC, e.id ASC
    ";
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map([], row_to_episode_summary)?;
    collect_rows(rows)
}

fn create_episode_connection(
    connection: &mut Connection,
    request: EpisodeCreateRequest,
) -> AppResult<EpisodeSummary> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let episode = create_episode_in_transaction(&transaction, request)?;
    transaction.commit()?;
    Ok(episode)
}

fn create_episode_in_transaction(
    transaction: &Transaction<'_>,
    request: EpisodeCreateRequest,
) -> AppResult<EpisodeSummary> {
    let title = validate_title(&request.title)?;
    let seq = match request.seq {
        Some(value) => validate_seq(value)?,
        None => transaction.query_row(
            "SELECT COALESCE(MAX(seq), 0) + 1 FROM episodes",
            [],
            |row| row.get(0),
        )?,
    };
    validate_seq(seq)?;
    let slug = match request.slug.as_deref() {
        Some(value) => validate_slug(value)?,
        None => format!("ep-{seq:03}"),
    };
    ensure_episode_seq_available(transaction, seq, None)?;
    ensure_episode_slug_available(transaction, &slug, None)?;
    transaction.execute(
        "INSERT INTO episodes(seq, title, slug) VALUES (?1, ?2, ?3)",
        params![seq, title, slug],
    )?;
    let id = transaction.last_insert_rowid();
    episode_summary_by_id(transaction, id)
}

fn update_episode_connection(
    connection: &mut Connection,
    request: EpisodeUpdateRequest,
) -> AppResult<EpisodeSummary> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current = transaction
        .query_row(
            "SELECT seq, title, slug FROM episodes WHERE id=?1",
            [request.id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| episode_not_found(request.id))?;
    let seq = match request.seq {
        Some(value) => validate_seq(value)?,
        None => current.0,
    };
    let title = match request.title.as_deref() {
        Some(value) => validate_title(value)?,
        None => current.1,
    };
    let slug = match request.slug.as_deref() {
        Some(value) => validate_slug(value)?,
        // seq の変更だけでは slug を自動変更しない。
        None => current.2,
    };
    ensure_episode_seq_available(&transaction, seq, Some(request.id))?;
    ensure_episode_slug_available(&transaction, &slug, Some(request.id))?;
    transaction.execute(
        "UPDATE episodes
         SET seq=?1, title=?2, slug=?3,
             updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id=?4",
        params![seq, title, slug, request.id],
    )?;
    let episode = episode_summary_by_id(&transaction, request.id)?;
    transaction.commit()?;
    Ok(episode)
}

fn reorder_episodes_connection(
    connection: &mut Connection,
    request: EpisodeReorderRequest,
) -> AppResult<()> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let existing_ids = ordered_ids(&transaction, "SELECT id FROM episodes ORDER BY seq, id")?;
    validate_complete_order(&existing_ids, &request.ordered_ids, "エピソード")?;

    // seq には UNIQUE 制約がある。中間値を一度予約領域へ逃がしてから再採番する。
    let max_abs: i64 = transaction.query_row(
        "SELECT COALESCE(MAX(ABS(seq)), 0) FROM episodes",
        [],
        |row| row.get(0),
    )?;
    let temporary_base = max_abs
        .checked_add(request.ordered_ids.len() as i64)
        .and_then(|value| value.checked_add(1))
        .ok_or_else(|| AppError::new("sequence_overflow", "エピソード順を更新できません。"))?;
    {
        let mut temporary = transaction.prepare("UPDATE episodes SET seq=?1 WHERE id=?2")?;
        for (index, id) in request.ordered_ids.iter().enumerate() {
            temporary.execute(params![temporary_base + index as i64, id])?;
        }
    }
    {
        let mut final_order = transaction.prepare(
            "UPDATE episodes
             SET seq=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
             WHERE id=?2",
        )?;
        for (index, id) in request.ordered_ids.iter().enumerate() {
            final_order.execute(params![index as i64 + 1, id])?;
        }
    }
    transaction.commit()?;
    Ok(())
}

fn list_episode_ranges_connection(
    connection: &Connection,
    episode_id: i64,
) -> AppResult<Vec<EpisodeRangeView>> {
    let mut statement = connection.prepare(
        "SELECT episode_id, start_post_id, end_post_id, created_at
         FROM episode_ranges
         WHERE episode_id=?1
         ORDER BY created_at ASC, start_post_id ASC, end_post_id ASC",
    )?;
    let rows = statement.query_map([episode_id], |row| {
        Ok(EpisodeRangeView {
            episode_id: row.get(0)?,
            start_post_id: row.get(1)?,
            end_post_id: row.get(2)?,
            created_at: row.get(3)?,
        })
    })?;
    collect_rows(rows)
}

fn create_episode_range_connection(
    connection: &mut Connection,
    request: EpisodeRangeCreateRequest,
) -> AppResult<EpisodeRangeMaterialization> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let result = create_episode_range_in_transaction(&transaction, request)?;
    transaction.commit()?;
    Ok(result)
}

fn create_episode_range_in_transaction(
    transaction: &Transaction<'_>,
    request: EpisodeRangeCreateRequest,
) -> AppResult<EpisodeRangeMaterialization> {
    ensure_episode_exists(transaction, request.episode_id)?;
    let start = post_position(transaction, request.start_post_id)?
        .ok_or_else(|| post_not_found(request.start_post_id))?;
    let end = post_position(transaction, request.end_post_id)?
        .ok_or_else(|| post_not_found(request.end_post_id))?;
    if start > end {
        return Err(AppError::new(
            "invalid_episode_range",
            "開始投稿は終了投稿より前に指定してください。",
        ));
    }
    let duplicate: bool = transaction.query_row(
        "SELECT EXISTS(
            SELECT 1 FROM episode_ranges
            WHERE episode_id=?1 AND start_post_id=?2 AND end_post_id=?3
        )",
        params![
            request.episode_id,
            request.start_post_id,
            request.end_post_id
        ],
        |row| row.get(0),
    )?;
    if duplicate {
        return Err(AppError::new(
            "duplicate_episode_range",
            "同じ投稿範囲はすでにエピソードへ追加されています。",
        ));
    }
    transaction.execute(
        "INSERT INTO episode_ranges(episode_id, start_post_id, end_post_id) VALUES (?1, ?2, ?3)",
        params![
            request.episode_id,
            request.start_post_id,
            request.end_post_id
        ],
    )?;

    let post_ids = post_ids_in_global_range(transaction, start, end)?;
    let mut next_order = next_episode_post_order(transaction, request.episode_id)?;
    let mut materialized_count = 0;
    let mut insert = transaction.prepare(
        "INSERT OR IGNORE INTO episode_posts
             (episode_id, post_id, display_order, include, is_header, origin, edits_json)
         VALUES (?1, ?2, ?3, 1, 0, 'range', '{}')",
    )?;
    for post_id in post_ids {
        let changed = insert.execute(params![request.episode_id, post_id, next_order])?;
        if changed == 1 {
            next_order += 1;
            materialized_count += 1;
        }
    }
    drop(insert);
    Ok(EpisodeRangeMaterialization {
        episode_id: request.episode_id,
        start_post_id: request.start_post_id,
        end_post_id: request.end_post_id,
        materialized_count,
    })
}

fn create_episode_from_range_connection(
    connection: &mut Connection,
    request: EpisodeFromRangeCreateRequest,
) -> AppResult<EpisodeFromRangeCreateResult> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let episode = create_episode_in_transaction(
        &transaction,
        EpisodeCreateRequest {
            seq: request.seq,
            title: request.title,
            slug: request.slug,
        },
    )?;
    let range = create_episode_range_in_transaction(
        &transaction,
        EpisodeRangeCreateRequest {
            episode_id: episode.id,
            start_post_id: request.start_post_id,
            end_post_id: request.end_post_id,
        },
    )?;
    // materialize 後の集計値を返す。作成直後の summary（post_count=0）を返さない。
    let episode = episode_summary_by_id(&transaction, episode.id)?;
    transaction.commit()?;
    Ok(EpisodeFromRangeCreateResult { episode, range })
}

fn add_episode_source_post_connection(
    connection: &mut Connection,
    request: EpisodeSourcePostAddRequest,
) -> AppResult<EpisodePostView> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_episode_exists(&transaction, request.episode_id)?;
    ensure_post_exists(&transaction, request.post_id)?;
    let exists: bool = transaction.query_row(
        "SELECT EXISTS(SELECT 1 FROM episode_posts WHERE episode_id=?1 AND post_id=?2)",
        params![request.episode_id, request.post_id],
        |row| row.get(0),
    )?;
    if exists {
        return Err(AppError::new(
            "duplicate_episode_post",
            "この投稿はすでにエピソードへ追加されています。",
        ));
    }
    let display_order = next_episode_post_order(&transaction, request.episode_id)?;
    transaction.execute(
        "INSERT INTO episode_posts
             (episode_id, post_id, display_order, include, is_header, origin, edits_json)
         VALUES (?1, ?2, ?3, ?4, ?5, 'manual', '{}')",
        params![
            request.episode_id,
            request.post_id,
            display_order,
            bool_to_i64(request.include.unwrap_or(true)),
            bool_to_i64(request.is_header.unwrap_or(false)),
        ],
    )?;
    let post = episode_post_by_ids(&transaction, request.episode_id, request.post_id)?;
    transaction.commit()?;
    Ok(post)
}

#[cfg(test)]
fn list_episode_posts_connection(
    connection: &Connection,
    episode_id: i64,
) -> AppResult<Vec<EpisodePostView>> {
    let mut statement = connection.prepare(&episode_post_select_sql("WHERE ep.episode_id=?1"))?;
    let rows = statement.query_map([episode_id], row_to_episode_post_view)?;
    collect_rows(rows)
}

fn list_episode_posts_page_connection(
    connection: &Connection,
    request: EpisodePostListRequest,
) -> AppResult<Page<EpisodePostView>> {
    let offset = request.offset.unwrap_or(0).max(0);
    let limit = request
        .limit
        .unwrap_or(DEFAULT_POST_PAGE_LIMIT)
        .clamp(1, MAX_POST_PAGE_LIMIT);
    let total = connection.query_row(
        "SELECT COUNT(*) FROM episode_posts WHERE episode_id=?1",
        [request.episode_id],
        |row| row.get(0),
    )?;
    let sql = format!(
        "{} LIMIT ?2 OFFSET ?3",
        episode_post_select_sql("WHERE ep.episode_id=?1")
    );
    let mut statement = connection.prepare(&sql)?;
    let rows = statement.query_map(
        params![request.episode_id, limit, offset],
        row_to_episode_post_view,
    )?;
    Ok(Page {
        items: collect_rows(rows)?,
        total,
        offset,
        limit,
    })
}

fn reorder_episode_posts_connection(
    connection: &mut Connection,
    request: EpisodePostReorderRequest,
) -> AppResult<()> {
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    ensure_episode_exists(&transaction, request.episode_id)?;
    if request.ordered_post_ids.is_empty() {
        return Ok(());
    }
    let unique: HashSet<_> = request.ordered_post_ids.iter().copied().collect();
    if unique.len() != request.ordered_post_ids.len() {
        return Err(AppError::new(
            "invalid_episode_post_order",
            "並べ替え対象に重複した投稿があります。",
        ));
    }
    let mut positions = Vec::with_capacity(request.ordered_post_ids.len());
    for post_id in &request.ordered_post_ids {
        let position = transaction
            .query_row(
                "SELECT display_order FROM episode_posts WHERE episode_id=?1 AND post_id=?2",
                params![request.episode_id, post_id],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .ok_or_else(|| episode_post_not_found(request.episode_id, *post_id))?;
        positions.push(position);
    }
    positions.sort_unstable();
    let mut statement = transaction.prepare(
        "UPDATE episode_posts
         SET display_order=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE episode_id=?2 AND post_id=?3",
    )?;
    for (display_order, post_id) in positions.iter().zip(&request.ordered_post_ids) {
        statement.execute(params![display_order, request.episode_id, post_id])?;
    }
    drop(statement);
    transaction.commit()?;
    Ok(())
}

fn update_episode_post_connection(
    connection: &mut Connection,
    request: EpisodePostUpdateRequest,
) -> AppResult<EpisodePostView> {
    if let Some(edits_json) = request.edits_json.as_deref() {
        validate_edits_json(edits_json)?;
    }
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let current = transaction
        .query_row(
            "SELECT include, is_header, edits_json
             FROM episode_posts WHERE episode_id=?1 AND post_id=?2",
            params![request.episode_id, request.post_id],
            |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, i64>(1)?,
                    row.get::<_, String>(2)?,
                ))
            },
        )
        .optional()?
        .ok_or_else(|| episode_post_not_found(request.episode_id, request.post_id))?;
    let include = request.include.unwrap_or(current.0 != 0);
    let is_header = request.is_header.unwrap_or(current.1 != 0);
    let edits_json = request.edits_json.unwrap_or(current.2);
    transaction.execute(
        "UPDATE episode_posts
         SET include=?1, is_header=?2, edits_json=?3,
             updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE episode_id=?4 AND post_id=?5",
        params![
            bool_to_i64(include),
            bool_to_i64(is_header),
            edits_json,
            request.episode_id,
            request.post_id
        ],
    )?;
    let post = episode_post_by_ids(&transaction, request.episode_id, request.post_id)?;
    transaction.commit()?;
    Ok(post)
}

fn bulk_update_episode_posts_connection(
    connection: &mut Connection,
    request: BulkEpisodePostUpdateRequest,
) -> AppResult<BulkEpisodePostUpdateResult> {
    let query = request.query.trim();
    if query.is_empty() {
        return Err(AppError::new(
            "invalid_bulk_query",
            "一括更新の検索文字列を入力してください。",
        ));
    }
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    if request.scope == EpisodePostBulkScope::Current {
        let episode_id = request.episode_id.ok_or_else(|| {
            AppError::new(
                "episode_id_required",
                "現在のエピソードを対象にするには episodeId が必要です。",
            )
        })?;
        ensure_episode_exists(&transaction, episode_id)?;
    }
    let (matched, changed) = match (request.scope, request.field) {
        (EpisodePostBulkScope::Current, EpisodePostBulkField::Uid) => {
            let episode_id = request.episode_id.expect("validated current episode id");
            let matched = count_episode_post_matches(
                &transaction,
                "ep.episode_id=?1 AND p.uid=?2",
                params![episode_id, query],
            )?;
            let changed = transaction.execute(
                "UPDATE episode_posts
                 SET include=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
                 WHERE episode_id=?2 AND include<>?1
                   AND post_id IN (SELECT id FROM posts WHERE uid=?3)",
                params![bool_to_i64(request.include), episode_id, query],
            )? as i64;
            (matched, changed)
        }
        (EpisodePostBulkScope::All, EpisodePostBulkField::Uid) => {
            let matched = count_episode_post_matches(&transaction, "p.uid=?1", params![query])?;
            let changed = transaction.execute(
                "UPDATE episode_posts
                 SET include=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
                 WHERE include<>?1
                   AND post_id IN (SELECT id FROM posts WHERE uid=?2)",
                params![bool_to_i64(request.include), query],
            )? as i64;
            (matched, changed)
        }
        (EpisodePostBulkScope::Current, EpisodePostBulkField::Name) => {
            let episode_id = request.episode_id.expect("validated current episode id");
            let lowered = query.to_lowercase();
            let matched = count_episode_post_matches(
                &transaction,
                "ep.episode_id=?1 AND instr(LOWER(COALESCE(p.name, '')), ?2) > 0",
                params![episode_id, lowered],
            )?;
            let changed = transaction.execute(
                "UPDATE episode_posts
                 SET include=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
                 WHERE episode_id=?2 AND include<>?1
                   AND post_id IN (
                       SELECT id FROM posts
                       WHERE instr(LOWER(COALESCE(name, '')), ?3) > 0
                   )",
                params![bool_to_i64(request.include), episode_id, lowered],
            )? as i64;
            (matched, changed)
        }
        (EpisodePostBulkScope::All, EpisodePostBulkField::Name) => {
            let lowered = query.to_lowercase();
            let matched = count_episode_post_matches(
                &transaction,
                "instr(LOWER(COALESCE(p.name, '')), ?1) > 0",
                params![lowered],
            )?;
            let changed = transaction.execute(
                "UPDATE episode_posts
                 SET include=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
                 WHERE include<>?1
                   AND post_id IN (
                       SELECT id FROM posts
                       WHERE instr(LOWER(COALESCE(name, '')), ?2) > 0
                   )",
                params![bool_to_i64(request.include), lowered],
            )? as i64;
            (matched, changed)
        }
    };
    transaction.commit()?;
    Ok(BulkEpisodePostUpdateResult { matched, changed })
}

fn count_episode_post_matches<P: rusqlite::Params>(
    transaction: &Transaction<'_>,
    where_sql: &str,
    parameters: P,
) -> AppResult<i64> {
    let sql = format!(
        "SELECT COUNT(*)
         FROM episode_posts AS ep
         JOIN posts AS p ON p.id=ep.post_id
         WHERE {where_sql}"
    );
    Ok(transaction.query_row(&sql, parameters, |row| row.get(0))?)
}

fn ordered_ids(transaction: &Transaction<'_>, sql: &str) -> AppResult<Vec<i64>> {
    let mut statement = transaction.prepare(sql)?;
    let rows = statement.query_map([], |row| row.get(0))?;
    collect_rows(rows)
}

fn apply_thread_order(transaction: &Transaction<'_>, ordered_ids: &[i64]) -> AppResult<()> {
    let mut statement = transaction.prepare(
        "UPDATE threads
         SET display_order=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')
         WHERE id=?2",
    )?;
    for (index, id) in ordered_ids.iter().enumerate() {
        statement.execute(params![index as i64 + 1, id])?;
    }
    Ok(())
}

fn validate_complete_order(
    existing_ids: &[i64],
    requested_ids: &[i64],
    label: &str,
) -> AppResult<()> {
    if existing_ids.len() != requested_ids.len() {
        return Err(AppError::new(
            "invalid_reorder",
            format!("{label}の並び替えには全件を指定してください。"),
        ));
    }
    let existing: HashSet<i64> = existing_ids.iter().copied().collect();
    let requested: HashSet<i64> = requested_ids.iter().copied().collect();
    if requested.len() != requested_ids.len() || existing != requested {
        return Err(AppError::new(
            "invalid_reorder",
            format!("{label}の並び替えに重複または存在しないIDが含まれています。"),
        ));
    }
    Ok(())
}

fn post_position(connection: &Connection, post_id: i64) -> AppResult<Option<PostPosition>> {
    Ok(connection
        .query_row(
            "SELECT t.display_order, t.id, p.number
             FROM posts AS p
             JOIN threads AS t ON t.id=p.thread_id
             WHERE p.id=?1",
            [post_id],
            |row| {
                Ok(PostPosition {
                    thread_display_order: row.get(0)?,
                    thread_id: row.get(1)?,
                    number: row.get(2)?,
                })
            },
        )
        .optional()?)
}

fn post_ids_in_global_range(
    connection: &Connection,
    start: PostPosition,
    end: PostPosition,
) -> AppResult<Vec<i64>> {
    let sql = "
        SELECT p.id
        FROM posts AS p
        JOIN threads AS t ON t.id=p.thread_id
        WHERE
            (
                t.display_order > ?1
                OR (t.display_order=?1 AND t.id > ?2)
                OR (t.display_order=?1 AND t.id=?2 AND p.number >= ?3)
            )
            AND
            (
                t.display_order < ?4
                OR (t.display_order=?4 AND t.id < ?5)
                OR (t.display_order=?4 AND t.id=?5 AND p.number <= ?6)
            )
        ORDER BY t.display_order ASC, t.id ASC, p.number ASC, p.id ASC
    ";
    let mut statement = connection.prepare(sql)?;
    let rows = statement.query_map(
        params![
            start.thread_display_order,
            start.thread_id,
            start.number,
            end.thread_display_order,
            end.thread_id,
            end.number,
        ],
        |row| row.get(0),
    )?;
    collect_rows(rows)
}

fn next_episode_post_order(connection: &Connection, episode_id: i64) -> AppResult<i64> {
    Ok(connection.query_row(
        "SELECT COALESCE(MAX(display_order), 0) + 1 FROM episode_posts WHERE episode_id=?1",
        [episode_id],
        |row| row.get(0),
    )?)
}

fn episode_summary_by_id(connection: &Connection, episode_id: i64) -> AppResult<EpisodeSummary> {
    connection
        .query_row(
            "SELECT e.id, e.seq, e.title, e.slug,
                    COUNT(ep.post_id) AS post_count,
                    COALESCE(SUM(CASE WHEN ep.include=1 THEN 1 ELSE 0 END), 0) AS included_count
             FROM episodes AS e
             LEFT JOIN episode_posts AS ep ON ep.episode_id=e.id
             WHERE e.id=?1
             GROUP BY e.id, e.seq, e.title, e.slug",
            [episode_id],
            row_to_episode_summary,
        )
        .optional()?
        .ok_or_else(|| episode_not_found(episode_id))
}

fn episode_post_by_ids(
    connection: &Connection,
    episode_id: i64,
    post_id: i64,
) -> AppResult<EpisodePostView> {
    connection
        .query_row(
            &episode_post_select_sql("WHERE ep.episode_id=?1 AND ep.post_id=?2"),
            params![episode_id, post_id],
            row_to_episode_post_view,
        )
        .optional()?
        .ok_or_else(|| episode_post_not_found(episode_id, post_id))
}

fn episode_post_select_sql(where_sql: &str) -> String {
    format!(
        "
        SELECT ep.episode_id,
               p.id, p.thread_id, p.number, p.name, p.trip, p.email, p.datetime_text,
               p.uid, p.body, p.source_present,
               ep.display_order, ep.include, ep.is_header, ep.origin, ep.edits_json
        FROM episode_posts AS ep
        JOIN posts AS p ON p.id=ep.post_id
        {where_sql}
        ORDER BY ep.is_header DESC, ep.display_order ASC, p.id ASC
        "
    )
}

fn row_to_post_view(row: &rusqlite::Row<'_>) -> rusqlite::Result<PostView> {
    Ok(PostView {
        id: row.get(0)?,
        thread_id: row.get(1)?,
        number: row.get(2)?,
        name: row.get(3)?,
        trip: row.get(4)?,
        email: row.get(5)?,
        datetime_text: row.get(6)?,
        uid: row.get(7)?,
        body: row.get(8)?,
        source_present: row.get::<_, i64>(9)? != 0,
    })
}

fn row_to_episode_summary(row: &rusqlite::Row<'_>) -> rusqlite::Result<EpisodeSummary> {
    Ok(EpisodeSummary {
        id: row.get(0)?,
        seq: row.get(1)?,
        title: row.get(2)?,
        slug: row.get(3)?,
        post_count: row.get(4)?,
        included_count: row.get(5)?,
    })
}

fn row_to_episode_post_view(row: &rusqlite::Row<'_>) -> rusqlite::Result<EpisodePostView> {
    Ok(EpisodePostView {
        episode_id: row.get(0)?,
        post: PostView {
            id: row.get(1)?,
            thread_id: row.get(2)?,
            number: row.get(3)?,
            name: row.get(4)?,
            trip: row.get(5)?,
            email: row.get(6)?,
            datetime_text: row.get(7)?,
            uid: row.get(8)?,
            body: row.get(9)?,
            source_present: row.get::<_, i64>(10)? != 0,
        },
        display_order: row.get(11)?,
        include: row.get::<_, i64>(12)? != 0,
        is_header: row.get::<_, i64>(13)? != 0,
        origin: row.get(14)?,
        edits_json: row.get(15)?,
    })
}

fn ensure_thread_exists(connection: &Connection, thread_id: i64) -> AppResult<()> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM threads WHERE id=?1)",
        [thread_id],
        |row| row.get(0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(thread_not_found(thread_id))
    }
}

fn ensure_episode_exists(connection: &Connection, episode_id: i64) -> AppResult<()> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM episodes WHERE id=?1)",
        [episode_id],
        |row| row.get(0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(episode_not_found(episode_id))
    }
}

fn ensure_post_exists(connection: &Connection, post_id: i64) -> AppResult<()> {
    let exists: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM posts WHERE id=?1)",
        [post_id],
        |row| row.get(0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(post_not_found(post_id))
    }
}

fn ensure_episode_seq_available(
    connection: &Connection,
    seq: i64,
    excluding_id: Option<i64>,
) -> AppResult<()> {
    let existing = connection
        .query_row("SELECT id FROM episodes WHERE seq=?1", [seq], |row| {
            row.get::<_, i64>(0)
        })
        .optional()?;
    if existing.is_some() && existing != excluding_id {
        return Err(AppError::new(
            "duplicate_episode_seq",
            "同じ表示順のエピソードがすでに存在します。",
        ));
    }
    Ok(())
}

fn ensure_episode_slug_available(
    connection: &Connection,
    slug: &str,
    excluding_id: Option<i64>,
) -> AppResult<()> {
    let existing = connection
        .query_row("SELECT id FROM episodes WHERE slug=?1", [slug], |row| {
            row.get::<_, i64>(0)
        })
        .optional()?;
    if existing.is_some() && existing != excluding_id {
        return Err(AppError::new(
            "duplicate_episode_slug",
            "同じ slug のエピソードがすでに存在します。",
        ));
    }
    Ok(())
}

fn validate_title(value: &str) -> AppResult<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(AppError::new(
            "invalid_episode_title",
            "エピソードタイトルを入力してください。",
        ));
    }
    Ok(value.to_owned())
}

fn validate_seq(value: i64) -> AppResult<i64> {
    if value <= 0 {
        return Err(AppError::new(
            "invalid_episode_seq",
            "エピソード順は 1 以上で指定してください。",
        ));
    }
    Ok(value)
}

fn validate_slug(value: &str) -> AppResult<String> {
    let value = value.trim().to_ascii_lowercase();
    let valid = !value.is_empty()
        && value.chars().count() <= 96
        && value
            .chars()
            .all(|character| character.is_alphanumeric() || character == '-')
        && !value.starts_with('-')
        && !value.ends_with('-')
        && !value.contains("--");
    if !valid {
        return Err(AppError::new(
            "invalid_episode_slug",
            "slugは96文字以内の英数字・日本語・ハイフンで指定してください。",
        ));
    }
    Ok(value)
}

fn validate_edits_json(value: &str) -> AppResult<()> {
    let parsed: serde_json::Value = serde_json::from_str(value).map_err(|error| {
        AppError::with_details(
            "invalid_episode_post_edits",
            "投稿編集情報は JSON object で指定してください。",
            error.to_string(),
        )
    })?;
    if parsed.is_object() {
        Ok(())
    } else {
        Err(AppError::new(
            "invalid_episode_post_edits",
            "投稿編集情報は JSON object で指定してください。",
        ))
    }
}

fn normalized_optional(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn bool_to_i64(value: bool) -> i64 {
    i64::from(value)
}

fn thread_not_found(thread_id: i64) -> AppError {
    AppError::new(
        "thread_not_found",
        format!("ID {thread_id} のスレッドが見つかりません。"),
    )
}

fn episode_not_found(episode_id: i64) -> AppError {
    AppError::new(
        "episode_not_found",
        format!("ID {episode_id} のエピソードが見つかりません。"),
    )
}

fn post_not_found(post_id: i64) -> AppError {
    AppError::new(
        "post_not_found",
        format!("ID {post_id} の投稿が見つかりません。"),
    )
}

fn episode_post_not_found(episode_id: i64, post_id: i64) -> AppError {
    AppError::new(
        "episode_post_not_found",
        format!("エピソード {episode_id} に投稿 {post_id} は含まれていません。"),
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct PostPosition {
    thread_display_order: i64,
    thread_id: i64,
    number: i64,
}

fn collect_rows<T>(
    rows: rusqlite::MappedRows<'_, impl FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>>,
) -> AppResult<Vec<T>> {
    rows.collect::<Result<Vec<_>, _>>().map_err(AppError::from)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::infrastructure::sqlite::open_in_memory;

    fn fixture_connection() -> Connection {
        let connection = open_in_memory().expect("in-memory database");
        connection
            .execute_batch(
                "
                INSERT INTO threads(id, title, display_order) VALUES
                    (1, '一番目のスレッド', 20),
                    (2, '二番目のスレッド', 10),
                    (3, '別の話題', 30);
                INSERT INTO posts(id, thread_id, number, name, uid, body) VALUES
                    (11, 1, 1, 'Alice', 'UID-A', 'alpha body'),
                    (12, 1, 2, 'ALICIA', 'UID-B', 'needle in body'),
                    (20, 2, 1, 'Bob', 'UID-A', 'second thread'),
                    (21, 2, 2, 'Carol', 'UID-C', 'tail post'),
                    (30, 3, 1, 'Dora', 'UID-D', 'other topic');
                ",
            )
            .expect("fixture rows");
        connection
    }

    #[test]
    fn threads_filter_and_global_reorder_are_safe() {
        let mut connection = fixture_connection();
        let filtered = list_threads_connection(&connection, Some("番目")).expect("filter threads");
        assert_eq!(
            filtered.iter().map(|item| item.id).collect::<Vec<_>>(),
            vec![2, 1]
        );
        assert_eq!(filtered[0].post_count, 2);

        let error = reorder_threads_connection(
            &mut connection,
            ThreadReorderRequest {
                ordered_ids: vec![1, 2, 3],
                title_filter: Some("一番".into()),
            },
        )
        .expect_err("filtered reorder must fail");
        assert_eq!(error.code, "thread_reorder_filtered");

        reorder_threads_connection(
            &mut connection,
            ThreadReorderRequest {
                ordered_ids: vec![3, 1, 2],
                title_filter: None,
            },
        )
        .expect("global reorder");
        let listed = list_threads_connection(&connection, None).expect("listed threads");
        assert_eq!(
            listed.iter().map(|item| item.id).collect::<Vec<_>>(),
            vec![3, 1, 2]
        );
        assert_eq!(
            listed
                .iter()
                .map(|item| item.display_order)
                .collect::<Vec<_>>(),
            vec![1, 2, 3]
        );
    }

    #[test]
    fn post_search_covers_every_required_field_and_caps_page_size() {
        let connection = fixture_connection();
        for (query, expected) in [
            ("needle", vec![12]),
            ("Alice", vec![11]),
            ("UID-B", vec![12]),
            ("2", vec![12]),
        ] {
            let page = list_posts_connection(
                &connection,
                PostListRequest {
                    thread_id: 1,
                    query: Some(query.into()),
                    offset: Some(0),
                    limit: Some(999),
                },
            )
            .expect("post search");
            assert_eq!(
                page.items.iter().map(|item| item.id).collect::<Vec<_>>(),
                expected
            );
            assert_eq!(page.limit, MAX_POST_PAGE_LIMIT);
        }
        let second = list_posts_connection(
            &connection,
            PostListRequest {
                thread_id: 1,
                query: None,
                offset: Some(1),
                limit: Some(1),
            },
        )
        .expect("second page");
        assert_eq!(second.total, 2);
        assert_eq!(second.items[0].id, 12);
    }

    #[test]
    fn episode_crud_reorder_keeps_slug_stable() {
        let mut connection = fixture_connection();
        let first = create_episode_connection(
            &mut connection,
            EpisodeCreateRequest {
                seq: Some(1),
                title: "第一章".into(),
                slug: None,
            },
        )
        .expect("first episode");
        assert_eq!(first.slug, "ep-001");
        let updated = update_episode_connection(
            &mut connection,
            EpisodeUpdateRequest {
                id: first.id,
                seq: Some(9),
                title: Some("改題".into()),
                slug: None,
            },
        )
        .expect("update episode");
        assert_eq!(updated.slug, "ep-001");
        let second = create_episode_connection(
            &mut connection,
            EpisodeCreateRequest {
                seq: Some(2),
                title: "第二章".into(),
                slug: Some("second".into()),
            },
        )
        .expect("second episode");
        reorder_episodes_connection(
            &mut connection,
            EpisodeReorderRequest {
                ordered_ids: vec![first.id, second.id],
            },
        )
        .expect("reorder episodes");
        let episodes = list_episodes_connection(&connection).expect("episode list");
        assert_eq!(episodes[0].slug, "ep-001");
        assert_eq!(episodes[0].seq, 1);
        assert_eq!(episodes[1].slug, "second");

        let duplicate = create_episode_connection(
            &mut connection,
            EpisodeCreateRequest {
                seq: Some(3),
                title: "重複".into(),
                slug: Some("second".into()),
            },
        )
        .expect_err("duplicate slug");
        assert_eq!(duplicate.code, "duplicate_episode_slug");
    }

    #[test]
    fn ranges_follow_global_thread_order_and_do_not_overwrite_manual_provenance() {
        let mut connection = fixture_connection();
        let episode = create_episode_connection(
            &mut connection,
            EpisodeCreateRequest {
                seq: Some(1),
                title: "範囲".into(),
                slug: None,
            },
        )
        .expect("episode");
        let manual = add_episode_source_post_connection(
            &mut connection,
            EpisodeSourcePostAddRequest {
                episode_id: episode.id,
                post_id: 12,
                include: Some(false),
                is_header: Some(true),
            },
        )
        .expect("manual post");
        assert_eq!(manual.origin, "manual");
        let duplicate_manual = add_episode_source_post_connection(
            &mut connection,
            EpisodeSourcePostAddRequest {
                episode_id: episode.id,
                post_id: 12,
                include: None,
                is_header: None,
            },
        )
        .expect_err("manual duplicate");
        assert_eq!(duplicate_manual.code, "duplicate_episode_post");
        let range = create_episode_range_connection(
            &mut connection,
            EpisodeRangeCreateRequest {
                episode_id: episode.id,
                // Thread 2 (display_order=10) #1 through Thread 1 (display_order=20) #2.
                start_post_id: 20,
                end_post_id: 12,
            },
        )
        .expect("range");
        assert_eq!(range.materialized_count, 3);
        let posts = list_episode_posts_connection(&connection, episode.id).expect("episode posts");
        let manual_after = posts
            .iter()
            .find(|post| post.post.id == 12)
            .expect("manual remains");
        assert_eq!(manual_after.origin, "manual");
        assert!(!manual_after.include);
        assert!(manual_after.is_header);
        assert_eq!(
            posts.iter().map(|post| post.post.id).collect::<Vec<_>>(),
            vec![12, 20, 21, 11]
        );
        let duplicate = create_episode_range_connection(
            &mut connection,
            EpisodeRangeCreateRequest {
                episode_id: episode.id,
                start_post_id: 20,
                end_post_id: 12,
            },
        )
        .expect_err("same range");
        assert_eq!(duplicate.code, "duplicate_episode_range");
    }

    #[test]
    fn create_episode_from_range_is_atomic() {
        let mut connection = fixture_connection();
        let error = create_episode_from_range_connection(
            &mut connection,
            EpisodeFromRangeCreateRequest {
                seq: Some(1),
                title: "失敗する章".into(),
                slug: Some("will-not-remain".into()),
                // Thread 1 is globally after Thread 2, so this is an invalid reverse range.
                start_post_id: 12,
                end_post_id: 20,
            },
        )
        .expect_err("invalid range rolls back the episode");
        assert_eq!(error.code, "invalid_episode_range");
        let count: i64 = connection
            .query_row("SELECT COUNT(*) FROM episodes", [], |row| row.get(0))
            .expect("episode count");
        assert_eq!(count, 0);

        let created = create_episode_from_range_connection(
            &mut connection,
            EpisodeFromRangeCreateRequest {
                seq: Some(1),
                title: "最初の章".into(),
                slug: Some("first".into()),
                start_post_id: 20,
                end_post_id: 12,
            },
        )
        .expect("create episode and range");
        assert_eq!(created.episode.slug, "first");
        assert_eq!(created.episode.post_count, 4);
        assert_eq!(created.episode.included_count, 4);
        assert_eq!(created.range.materialized_count, 4);
    }

    #[test]
    fn episode_post_updates_reorder_and_bulk_selection_are_transactional() {
        let mut connection = fixture_connection();
        let first = create_episode_connection(
            &mut connection,
            EpisodeCreateRequest {
                seq: Some(1),
                title: "一".into(),
                slug: None,
            },
        )
        .expect("first episode");
        let second = create_episode_connection(
            &mut connection,
            EpisodeCreateRequest {
                seq: Some(2),
                title: "二".into(),
                slug: None,
            },
        )
        .expect("second episode");
        for post_id in [11, 12, 20] {
            add_episode_source_post_connection(
                &mut connection,
                EpisodeSourcePostAddRequest {
                    episode_id: first.id,
                    post_id,
                    include: None,
                    is_header: None,
                },
            )
            .expect("add first episode post");
        }
        add_episode_source_post_connection(
            &mut connection,
            EpisodeSourcePostAddRequest {
                episode_id: second.id,
                post_id: 11,
                include: None,
                is_header: None,
            },
        )
        .expect("same source into second episode");
        reorder_episode_posts_connection(
            &mut connection,
            EpisodePostReorderRequest {
                episode_id: first.id,
                ordered_post_ids: vec![20, 12, 11],
            },
        )
        .expect("reorder episode posts");
        let updated = update_episode_post_connection(
            &mut connection,
            EpisodePostUpdateRequest {
                episode_id: first.id,
                post_id: 12,
                include: Some(false),
                is_header: Some(true),
                edits_json: Some(r#"{"body":"edited"}"#.into()),
            },
        )
        .expect("update episode post");
        assert!(updated.is_header);
        assert!(!updated.include);
        let result = bulk_update_episode_posts_connection(
            &mut connection,
            BulkEpisodePostUpdateRequest {
                scope: EpisodePostBulkScope::All,
                episode_id: None,
                field: EpisodePostBulkField::Uid,
                query: "UID-A".into(),
                include: false,
            },
        )
        .expect("UID bulk update");
        assert_eq!(result.matched, 3);
        assert_eq!(result.changed, 3);
        let result = bulk_update_episode_posts_connection(
            &mut connection,
            BulkEpisodePostUpdateRequest {
                scope: EpisodePostBulkScope::Current,
                episode_id: Some(first.id),
                field: EpisodePostBulkField::Name,
                query: "ali".into(),
                include: true,
            },
        )
        .expect("case insensitive name bulk update");
        assert_eq!(result.matched, 2);
        assert_eq!(result.changed, 2);
        let listed = list_episode_posts_connection(&connection, first.id).expect("list posts");
        assert_eq!(listed[0].post.id, 12);
        assert!(listed[0].include);
        assert_eq!(
            listed
                .iter()
                .skip(1)
                .map(|post| post.post.id)
                .collect::<Vec<_>>(),
            vec![20, 11]
        );
        let page = list_episode_posts_page_connection(
            &connection,
            EpisodePostListRequest {
                episode_id: first.id,
                offset: Some(1),
                limit: Some(1),
            },
        )
        .expect("paged episode posts");
        assert_eq!(page.total, 3);
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.offset, 1);
    }
}
