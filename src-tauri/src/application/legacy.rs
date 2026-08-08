//! 旧 `aa-matome-tools` プロジェクトを読み取り専用で取り込む処理。
//!
//! 旧プロジェクトには複数世代の JSON が共存しうるため、scan は候補を列挙するだけ
//! に留める。呼び出し側が明示的に選んだ JSON だけを import する。

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Transaction};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::application::AppState;
use crate::domain::{AppError, AppResult, ImportCounts};
use crate::infrastructure::sqlite;

const LEGACY_DATABASE: &str = "shitaraba.db";
const LEGACY_JSON_DIRECTORIES: [&str; 4] =
    ["004_episodes", "004_json", "005_episodes", "006_episodes"];

/// 旧プロジェクト内で見つかった、利用者が選択可能な JSON。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LegacyJsonCandidate {
    pub path: String,
    pub relative_path: String,
    pub directory: String,
    pub format: String,
    pub episode_count: i64,
    pub post_count: i64,
    pub valid: bool,
    pub warning: Option<String>,
}

/// 旧プロジェクトの検出結果。`json_candidates` は選択を意味しない。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LegacyScanResult {
    pub legacy_root: String,
    pub database_path: Option<String>,
    pub raw_html_path: Option<String>,
    pub detected_directories: Vec<String>,
    pub json_candidates: Vec<LegacyJsonCandidate>,
    pub counts: ImportCounts,
    pub warnings: Vec<String>,
}

/// 取り込み後に表示する、警告・衝突を含む集計。
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct LegacyImportResult {
    pub counts: ImportCounts,
    pub warnings: Vec<String>,
    pub conflicts: Vec<String>,
}

#[derive(Debug, Clone)]
struct LegacyThread {
    id: i64,
    title: String,
    source_path: String,
    display_order: Option<i64>,
}

#[derive(Debug, Clone)]
struct LegacyPost {
    id: i64,
    thread_id: i64,
    number: i64,
    name: Option<String>,
    trip: Option<String>,
    email: Option<String>,
    datetime_text: Option<String>,
    uid: Option<String>,
    body: String,
}

#[derive(Debug, Clone)]
struct LegacyRangeEpisode {
    id: i64,
    seq: i64,
    title: String,
    start_thread_id: i64,
    start_number: i64,
    end_thread_id: i64,
    end_number: i64,
}

#[derive(Debug, Clone)]
struct LegacySnapshot {
    threads: Vec<LegacyThread>,
    posts: Vec<LegacyPost>,
    anchors: Vec<(i64, i64)>,
    range_episodes: Vec<LegacyRangeEpisode>,
}

#[derive(Debug, Clone)]
struct RawObject {
    source: PathBuf,
    hash: String,
    byte_length: u64,
}

#[derive(Debug, Clone)]
struct EpisodeInput {
    seq: Option<i64>,
    title: String,
    slug: Option<String>,
    posts: Vec<EpisodePostInput>,
}

#[derive(Debug, Clone)]
struct EpisodePostInput {
    legacy_thread_id: i64,
    number: i64,
    include: bool,
    is_header: bool,
    display_order: i64,
    edits_json: String,
}

/// 旧プロジェクトを走査する。JSON はここで自動選択しない。
pub fn scan_legacy_project(legacy_root: &Path) -> AppResult<LegacyScanResult> {
    let root = canonical_directory(
        legacy_root,
        "legacy_project_not_found",
        "旧プロジェクトのフォルダーが見つかりません。",
    )?;
    let mut warnings = Vec::new();
    let mut detected_directories = Vec::new();
    let db_path = root.join(LEGACY_DATABASE);
    let raw_path = root.join("001_raw_html_dl");

    if raw_path.is_dir() {
        detected_directories.push("001_raw_html_dl".to_owned());
    }
    for name in LEGACY_JSON_DIRECTORIES {
        if root.join(name).is_dir() {
            detected_directories.push(name.to_owned());
        }
    }

    let mut counts = ImportCounts::default();
    let database_path = if db_path.is_file() {
        match read_legacy_counts(&db_path) {
            Ok(found) => counts = found,
            Err(error) => warnings.push(format!("旧SQLiteを集計できません: {}", error.message)),
        }
        Some(display_path(&db_path))
    } else {
        warnings
            .push("shitaraba.db が見つかりません。投稿データの取り込みはできません。".to_owned());
        None
    };

    let mut json_candidates = Vec::new();
    for directory in LEGACY_JSON_DIRECTORIES {
        let candidate_dir = root.join(directory);
        if !candidate_dir.is_dir() {
            continue;
        }
        let files = json_files(&candidate_dir)?;
        let mut episode_count = 0;
        let mut post_count = 0;
        let mut formats = HashSet::new();
        let mut candidate_warnings = Vec::new();
        for path in &files {
            match inspect_json_candidate(&root, directory, path) {
                Ok(candidate) => {
                    episode_count += candidate.episode_count;
                    post_count += candidate.post_count;
                    formats.insert(candidate.format);
                }
                Err(error) => candidate_warnings.push(format!(
                    "{}: {}",
                    relative_display_path(&root, path),
                    error.message
                )),
            }
        }
        let mut formats = formats.into_iter().collect::<Vec<_>>();
        formats.sort();
        json_candidates.push(LegacyJsonCandidate {
            path: display_path(&candidate_dir),
            relative_path: relative_display_path(&root, &candidate_dir),
            directory: directory.to_owned(),
            format: formats.join(" + "),
            episode_count,
            post_count,
            valid: episode_count > 0,
            warning: (!candidate_warnings.is_empty()).then(|| candidate_warnings.join(" / ")),
        });
    }
    json_candidates.sort_by(|left, right| left.relative_path.cmp(&right.relative_path));

    Ok(LegacyScanResult {
        legacy_root: display_path(&root),
        database_path,
        raw_html_path: raw_path.is_dir().then(|| display_path(&raw_path)),
        detected_directories,
        json_candidates,
        counts,
        warnings,
    })
}

/// 現在開いている新プロジェクトへ、旧プロジェクトを一度だけ取り込む。
///
/// `selected_json_paths` が空の場合は JSON を勝手に選ばず、旧DBの範囲定義から
/// エピソード投稿を展開する。DB書込みは単一transactionに閉じ、raw は先に staging
/// へ複製してから CAS として確定する。
pub fn import_legacy_project(
    state: &AppState,
    legacy_root: &Path,
    selected_json_paths: &[String],
) -> AppResult<LegacyImportResult> {
    let project_root = state.project_root()?;
    let legacy_root = canonical_directory(
        legacy_root,
        "legacy_project_not_found",
        "旧プロジェクトのフォルダーが見つかりません。",
    )?;
    let database_path = legacy_root.join(LEGACY_DATABASE);
    if !database_path.is_file() {
        return Err(AppError::new(
            "legacy_database_missing",
            "旧プロジェクトに shitaraba.db が見つかりません。",
        ));
    }

    let snapshot = read_legacy_snapshot(&database_path)?;
    let mut warnings = Vec::new();
    let mut conflicts = Vec::new();
    let selected_json = read_selected_json(&legacy_root, selected_json_paths, &mut warnings)?;
    let raw_objects = collect_raw_objects(&legacy_root.join("001_raw_html_dl"), &mut warnings)?;

    let staging_root = create_staging_directory(&project_root)?;
    let staging_result = stage_raw_objects(&staging_root, &raw_objects);
    if let Err(error) = staging_result {
        let _ = fs::remove_dir_all(&staging_root);
        return Err(error);
    }

    let mut final_raw_paths = Vec::new();
    let result = (|| {
        materialize_raw_objects(
            &project_root,
            &staging_root,
            &raw_objects,
            &mut final_raw_paths,
        )?;
        let mut target = sqlite::open(&project_root)?;
        ensure_import_target_is_empty(&target)?;
        let transaction = target.transaction()?;
        let counts = import_snapshot(
            &transaction,
            &snapshot,
            &raw_objects,
            &selected_json,
            !selected_json_paths.is_empty(),
            &mut warnings,
            &mut conflicts,
        )?;
        transaction.commit()?;
        Ok(counts)
    })();

    let _ = fs::remove_dir_all(&staging_root);
    match result {
        Ok(mut counts) => {
            counts.warnings = warnings.len() as i64;
            counts.conflicts = conflicts.len() as i64;
            Ok(LegacyImportResult {
                counts,
                warnings,
                conflicts,
            })
        }
        Err(error) => {
            // transaction が失敗しても既存の CAS object は消さない。今回作成した物だけ
            // を回収し、プロジェクトDBには半端な投稿を残さない。
            for path in final_raw_paths {
                let _ = fs::remove_file(path);
            }
            Err(error)
        }
    }
}

fn canonical_directory(path: &Path, code: &str, message: &str) -> AppResult<PathBuf> {
    if !path.is_dir() {
        return Err(AppError::new(code, message));
    }
    path.canonicalize().map_err(AppError::from)
}

fn display_path(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

fn relative_display_path(root: &Path, path: &Path) -> String {
    path.strip_prefix(root)
        .unwrap_or(path)
        .to_string_lossy()
        .replace('\\', "/")
}

fn json_files(directory: &Path) -> AppResult<Vec<PathBuf>> {
    let mut files = Vec::new();
    let entries = fs::read_dir(directory)?;
    for entry in entries {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_file()
            && entry
                .path()
                .extension()
                .is_some_and(|extension| extension.eq_ignore_ascii_case("json"))
        {
            files.push(entry.path());
        }
    }
    files.sort();
    Ok(files)
}

fn inspect_json_candidate(
    root: &Path,
    directory: &str,
    path: &Path,
) -> AppResult<LegacyJsonCandidate> {
    let value = read_json(path)?;
    let object = value.as_object().ok_or_else(|| {
        AppError::new(
            "legacy_json_invalid",
            "旧JSONの最上位はオブジェクトである必要があります。",
        )
    })?;
    let (format, episode_count, post_count) =
        if let Some(episodes) = object.get("episodes").and_then(Value::as_array) {
            (
                "episode_manifest".to_owned(),
                episodes.len() as i64,
                episodes
                    .iter()
                    .filter_map(|episode| episode.get("posts").and_then(Value::as_array))
                    .map(|posts| posts.len() as i64)
                    .sum(),
            )
        } else if let Some(items) = object.get("items").and_then(Value::as_array) {
            ("viewer_items".to_owned(), 1, items.len() as i64)
        } else {
            return Err(AppError::new(
                "legacy_json_unsupported",
                "items または episodes を含む旧JSONではありません。",
            ));
        };
    Ok(LegacyJsonCandidate {
        path: display_path(path),
        relative_path: relative_display_path(root, path),
        directory: directory.to_owned(),
        format,
        episode_count,
        post_count,
        valid: true,
        warning: None,
    })
}

fn read_json(path: &Path) -> AppResult<Value> {
    let text = fs::read_to_string(path).map_err(AppError::from)?;
    serde_json::from_str(&text).map_err(|error| {
        AppError::with_details(
            "legacy_json_invalid",
            "旧JSONを読み込めませんでした。",
            format!("{}: {error}", path.display()),
        )
    })
}

fn read_legacy_connection(path: &Path) -> AppResult<Connection> {
    Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY).map_err(|error| {
        AppError::with_details(
            "legacy_database_open_failed",
            "旧SQLiteデータベースを読み取り専用で開けませんでした。",
            format!("{}: {error}", path.display()),
        )
    })
}

fn legacy_table_exists(connection: &Connection, table: &str) -> AppResult<bool> {
    connection
        .query_row(
            "SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1 LIMIT 1",
            [table],
            |_| Ok(()),
        )
        .optional()
        .map(|value| value.is_some())
        .map_err(AppError::from)
}

fn read_legacy_counts(path: &Path) -> AppResult<ImportCounts> {
    let connection = read_legacy_connection(path)?;
    if !legacy_table_exists(&connection, "threads")? || !legacy_table_exists(&connection, "posts")?
    {
        return Err(AppError::new(
            "legacy_schema_invalid",
            "旧SQLiteに threads/posts テーブルがありません。",
        ));
    }
    let mut counts = ImportCounts {
        threads: table_count(&connection, "threads")?,
        posts: table_count(&connection, "posts")?,
        ..ImportCounts::default()
    };
    if legacy_table_exists(&connection, "anchors")? {
        counts.references = table_count(&connection, "anchors")?;
    }
    if legacy_table_exists(&connection, "episodes")? {
        counts.episodes = table_count(&connection, "episodes")?;
    }
    Ok(counts)
}

fn table_count(connection: &Connection, table: &str) -> AppResult<i64> {
    // table 名は固定の旧スキーマ名だけを渡す内部関数である。
    connection
        .query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |row| {
            row.get(0)
        })
        .map_err(AppError::from)
}

fn read_legacy_snapshot(path: &Path) -> AppResult<LegacySnapshot> {
    let connection = read_legacy_connection(path)?;
    if !legacy_table_exists(&connection, "threads")? || !legacy_table_exists(&connection, "posts")?
    {
        return Err(AppError::new(
            "legacy_schema_invalid",
            "旧SQLiteに threads/posts テーブルがありません。",
        ));
    }

    let threads = {
        let mut statement = connection.prepare(
            "SELECT id, title, COALESCE(source_path, ''), display_order FROM threads ORDER BY id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(LegacyThread {
                id: row.get(0)?,
                title: row
                    .get::<_, Option<String>>(1)?
                    .unwrap_or_else(|| "無題スレッド".to_owned()),
                source_path: row.get(2)?,
                display_order: row.get(3)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let posts = {
        let mut statement = connection.prepare(
            "SELECT id, thread_id, number, name, trip, email, datetime, uid, body FROM posts ORDER BY thread_id, number, id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(LegacyPost {
                id: row.get(0)?,
                thread_id: row.get(1)?,
                number: row.get(2)?,
                name: row.get(3)?,
                trip: row.get(4)?,
                email: row.get(5)?,
                datetime_text: row.get(6)?,
                uid: row.get(7)?,
                body: row.get::<_, Option<String>>(8)?.unwrap_or_default(),
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    };
    let anchors = if legacy_table_exists(&connection, "anchors")? {
        let mut statement = connection.prepare("SELECT src_post_id, dst_post_id FROM anchors")?;
        let rows = statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?;
        rows.collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    let range_episodes = if legacy_table_exists(&connection, "episodes")? {
        let mut statement = connection.prepare(
            "SELECT id, seq, title, start_thread_id, start_number, end_thread_id, end_number FROM episodes ORDER BY seq, id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(LegacyRangeEpisode {
                id: row.get(0)?,
                seq: row.get(1)?,
                title: row
                    .get::<_, Option<String>>(2)?
                    .unwrap_or_else(|| "無題エピソード".to_owned()),
                start_thread_id: row.get(3)?,
                start_number: row.get(4)?,
                end_thread_id: row.get(5)?,
                end_number: row.get(6)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>()?
    } else {
        Vec::new()
    };
    Ok(LegacySnapshot {
        threads,
        posts,
        anchors,
        range_episodes,
    })
}

fn collect_raw_objects(
    raw_directory: &Path,
    warnings: &mut Vec<String>,
) -> AppResult<Vec<RawObject>> {
    if !raw_directory.is_dir() {
        warnings.push("001_raw_html_dl が見つからないため、生HTMLは取り込みません。".to_owned());
        return Ok(Vec::new());
    }
    let mut files = Vec::new();
    collect_files_recursively(raw_directory, &mut files, warnings)?;
    let mut hashes = HashSet::new();
    let mut objects = Vec::new();
    for source in files {
        let (hash, byte_length) = sha256_file(&source)?;
        if hashes.insert(hash.clone()) {
            objects.push(RawObject {
                source,
                hash,
                byte_length,
            });
        }
    }
    Ok(objects)
}

fn collect_files_recursively(
    directory: &Path,
    files: &mut Vec<PathBuf>,
    warnings: &mut Vec<String>,
) -> AppResult<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let file_type = entry.file_type()?;
        if file_type.is_symlink() {
            warnings.push(format!(
                "シンボリックリンクは取り込みません: {}",
                entry.path().display()
            ));
        } else if file_type.is_dir() {
            collect_files_recursively(&entry.path(), files, warnings)?;
        } else if file_type.is_file() {
            files.push(entry.path());
        }
    }
    Ok(())
}

fn sha256_file(path: &Path) -> AppResult<(String, u64)> {
    let file = File::open(path)?;
    let mut reader = BufReader::new(file);
    let mut digest = Sha256::new();
    let mut byte_length = 0_u64;
    let mut buffer = [0_u8; 64 * 1024];
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        digest.update(&buffer[..read]);
        byte_length += read as u64;
    }
    Ok((hex::encode(digest.finalize()), byte_length))
}

fn create_staging_directory(project_root: &Path) -> AppResult<PathBuf> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| {
            AppError::with_details(
                "clock_error",
                "時刻を取得できませんでした。",
                error.to_string(),
            )
        })?
        .as_nanos();
    for attempt in 0..32_u8 {
        let path = project_root.join(format!(
            ".legacy-import-staging-{}-{nonce}-{attempt}",
            std::process::id()
        ));
        match fs::create_dir(&path) {
            Ok(()) => return Ok(path),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(AppError::new(
        "staging_directory_failed",
        "取り込み用の一時フォルダーを作成できませんでした。",
    ))
}

fn stage_raw_objects(staging_root: &Path, raw_objects: &[RawObject]) -> AppResult<()> {
    let objects = staging_root.join("objects");
    fs::create_dir_all(&objects)?;
    for object in raw_objects {
        fs::copy(&object.source, objects.join(&object.hash))?;
    }
    Ok(())
}

/// `created` へ、今回新規作成した最終CAS objectだけを追加する。
fn materialize_raw_objects(
    project_root: &Path,
    staging_root: &Path,
    raw_objects: &[RawObject],
    created: &mut Vec<PathBuf>,
) -> AppResult<()> {
    let target_directory = project_root.join("raw").join("objects");
    fs::create_dir_all(&target_directory)?;
    for object in raw_objects {
        let target = target_directory.join(&object.hash);
        if target.exists() {
            continue;
        }
        let staged = staging_root.join("objects").join(&object.hash);
        match fs::rename(&staged, &target) {
            Ok(()) => created.push(target),
            Err(_) => {
                fs::copy(&staged, &target)?;
                created.push(target);
            }
        }
    }
    Ok(())
}

fn ensure_import_target_is_empty(connection: &Connection) -> AppResult<()> {
    let occupied: i64 = connection.query_row(
        "SELECT (SELECT COUNT(*) FROM threads) + (SELECT COUNT(*) FROM posts) + (SELECT COUNT(*) FROM episodes)",
        [],
        |row| row.get(0),
    )?;
    if occupied != 0 {
        return Err(AppError::new(
            "import_target_not_empty",
            "取り込み先プロジェクトには既にコンテンツがあります。空の新規プロジェクトを選んでください。",
        ));
    }
    Ok(())
}

fn read_selected_json(
    legacy_root: &Path,
    selected_json_paths: &[String],
    warnings: &mut Vec<String>,
) -> AppResult<Vec<EpisodeInput>> {
    let mut episodes = Vec::new();
    let mut seen = HashSet::new();
    for supplied_path in selected_json_paths {
        let supplied = PathBuf::from(supplied_path);
        let absolute = if supplied.is_absolute() {
            supplied
        } else {
            legacy_root.join(supplied)
        };
        let path = absolute.canonicalize().map_err(|error| {
            AppError::with_details(
                "legacy_json_not_found",
                "選択された旧JSONが見つかりません。",
                format!("{}: {error}", absolute.display()),
            )
        })?;
        if !path.starts_with(legacy_root) {
            return Err(AppError::new(
                "legacy_json_outside_project",
                "選択された旧JSONは旧プロジェクトの外にあります。",
            ));
        }
        let paths = if path.is_dir() {
            json_files(&path)?
        } else {
            vec![path]
        };
        for path in paths {
            if !seen.insert(path.clone()) {
                warnings.push(format!(
                    "重複して選択されたJSONを無視しました: {}",
                    path.display()
                ));
                continue;
            }
            episodes.extend(parse_episode_json(&path, warnings)?);
        }
    }
    Ok(episodes)
}

fn parse_episode_json(path: &Path, warnings: &mut Vec<String>) -> AppResult<Vec<EpisodeInput>> {
    let value = read_json(path)?;
    let object = value.as_object().ok_or_else(|| {
        AppError::new(
            "legacy_json_invalid",
            "旧JSONの最上位はオブジェクトである必要があります。",
        )
    })?;
    if let Some(episodes) = object.get("episodes").and_then(Value::as_array) {
        let mut result = Vec::new();
        for (index, episode) in episodes.iter().enumerate() {
            let episode = episode.as_object().ok_or_else(|| {
                AppError::with_details(
                    "legacy_json_invalid",
                    "episodes 内の要素はオブジェクトである必要があります。",
                    path.display().to_string(),
                )
            })?;
            let title = value_string(episode.get("title"))
                .unwrap_or_else(|| format!("{} #{}", file_title(path), index + 1));
            let posts = episode
                .get("posts")
                .and_then(Value::as_array)
                .ok_or_else(|| {
                    AppError::with_details(
                        "legacy_json_invalid",
                        "episodes 内の posts が配列ではありません。",
                        path.display().to_string(),
                    )
                })?;
            result.push(EpisodeInput {
                seq: value_i64(episode.get("seq")),
                title,
                slug: value_string(episode.get("slug")),
                posts: parse_episode_posts(posts, None, warnings, path)?,
            });
        }
        return Ok(result);
    }
    if let Some(items) = object.get("items").and_then(Value::as_array) {
        let selection = selection_set(object.get("selection"), warnings, path)?;
        return Ok(vec![EpisodeInput {
            seq: filename_sequence(path),
            title: file_title(path),
            slug: None,
            posts: parse_episode_posts(items, selection.as_ref(), warnings, path)?,
        }]);
    }
    Err(AppError::with_details(
        "legacy_json_unsupported",
        "items または episodes を含む旧JSONではありません。",
        path.display().to_string(),
    ))
}

fn selection_set(
    value: Option<&Value>,
    warnings: &mut Vec<String>,
    path: &Path,
) -> AppResult<Option<HashSet<(i64, i64)>>> {
    let Some(value) = value else {
        return Ok(None);
    };
    let selection = value.as_array().ok_or_else(|| {
        AppError::with_details(
            "legacy_json_invalid",
            "selection は配列である必要があります。",
            path.display().to_string(),
        )
    })?;
    let mut keys = HashSet::new();
    for entry in selection {
        let Some(entry) = entry.as_object() else {
            warnings.push(format!(
                "selection の不正な要素を無視しました: {}",
                path.display()
            ));
            continue;
        };
        let thread_id = value_i64(entry.get("thread_id"));
        let number = value_i64(entry.get("number"));
        match (thread_id, number) {
            (Some(thread_id), Some(number)) => {
                keys.insert((thread_id, number));
            }
            _ => warnings.push(format!(
                "selection の投稿IDを解釈できません: {}",
                path.display()
            )),
        }
    }
    Ok(Some(keys))
}

fn parse_episode_posts(
    posts: &[Value],
    selection: Option<&HashSet<(i64, i64)>>,
    warnings: &mut Vec<String>,
    path: &Path,
) -> AppResult<Vec<EpisodePostInput>> {
    let mut parsed = Vec::new();
    for (index, value) in posts.iter().enumerate() {
        let Some(post) = value.as_object() else {
            warnings.push(format!(
                "投稿でないJSON要素を無視しました: {}",
                path.display()
            ));
            continue;
        };
        let key = legacy_post_key(post);
        let Some((legacy_thread_id, number)) = key else {
            warnings.push(format!(
                "投稿IDを解釈できないため無視しました: {}",
                path.display()
            ));
            continue;
        };
        let include = selection
            .map(|selected| selected.contains(&(legacy_thread_id, number)))
            .unwrap_or_else(|| value_bool(post.get("include")).unwrap_or(true));
        let display_order = value_i64(post.get("display_order")).unwrap_or(index as i64 + 1);
        let edits_json = if let Some(edits_json) = value_string(post.get("edits_json")) {
            if serde_json::from_str::<Value>(&edits_json).is_ok() {
                edits_json
            } else {
                warnings.push(format!(
                    "edits_json が不正なため空にしました: {}",
                    path.display()
                ));
                "{}".to_owned()
            }
        } else {
            serde_json::to_string(
                post.get("edits")
                    .unwrap_or(&Value::Object(Default::default())),
            )
            .unwrap_or_else(|_| "{}".to_owned())
        };
        parsed.push(EpisodePostInput {
            legacy_thread_id,
            number,
            include,
            is_header: value_bool(post.get("header"))
                .or_else(|| value_bool(post.get("is_header")))
                .unwrap_or(false),
            display_order,
            edits_json,
        });
    }
    Ok(parsed)
}

fn legacy_post_key(post: &serde_json::Map<String, Value>) -> Option<(i64, i64)> {
    if let (Some(thread_id), Some(number)) = (
        value_i64(post.get("thread_id")),
        value_i64(post.get("number")),
    ) {
        return Some((thread_id, number));
    }
    let uid = value_string(post.get("post_uid"))?;
    let (thread_id, number) = uid.split_once('#')?;
    Some((thread_id.trim().parse().ok()?, number.trim().parse().ok()?))
}

fn value_string(value: Option<&Value>) -> Option<String> {
    value.and_then(Value::as_str).map(str::to_owned)
}

fn value_i64(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn value_bool(value: Option<&Value>) -> Option<bool> {
    match value? {
        Value::Bool(value) => Some(*value),
        Value::Number(value) => value.as_i64().map(|value| value != 0),
        Value::String(value) if value.eq_ignore_ascii_case("true") || value == "1" => Some(true),
        Value::String(value) if value.eq_ignore_ascii_case("false") || value == "0" => Some(false),
        _ => None,
    }
}

fn filename_sequence(path: &Path) -> Option<i64> {
    path.file_stem()?
        .to_string_lossy()
        .split('_')
        .next()?
        .parse()
        .ok()
}

fn file_title(path: &Path) -> String {
    let stem = path
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_else(|| "無題エピソード".to_owned());
    match stem.split_once('_') {
        Some((_, title)) if !title.trim().is_empty() => title.trim().to_owned(),
        _ => stem,
    }
}

fn import_snapshot(
    transaction: &Transaction<'_>,
    snapshot: &LegacySnapshot,
    raw_objects: &[RawObject],
    json_episodes: &[EpisodeInput],
    has_selected_json: bool,
    warnings: &mut Vec<String>,
    conflicts: &mut Vec<String>,
) -> AppResult<ImportCounts> {
    let mut counts = ImportCounts::default();
    let raw_by_name = raw_objects
        .iter()
        .filter_map(|object| {
            object
                .source
                .file_name()
                .map(|name| (name.to_string_lossy().into_owned(), object))
        })
        .collect::<HashMap<_, _>>();
    let mut thread_id_map = HashMap::new();
    let mut post_id_map = HashMap::new();
    let mut post_by_legacy_key = HashMap::new();

    let mut threads = snapshot.threads.clone();
    threads.sort_by_key(|thread| {
        (
            thread.display_order.is_none(),
            thread.display_order.unwrap_or(i64::MAX),
            thread.id,
        )
    });
    for (index, thread) in threads.iter().enumerate() {
        let document_id = insert_legacy_document(transaction, thread, &raw_by_name)?;
        let display_order = thread.display_order.unwrap_or(index as i64 + 1);
        transaction.execute(
            "INSERT INTO threads(source_document_id, title, display_order, legacy_thread_id) VALUES (?1, ?2, ?3, ?4)",
            params![document_id, thread.title, display_order, thread.id],
        )?;
        thread_id_map.insert(thread.id, transaction.last_insert_rowid());
        counts.threads += 1;
    }

    for post in &snapshot.posts {
        let Some(&thread_id) = thread_id_map.get(&post.thread_id) else {
            conflicts.push(format!(
                "存在しない旧スレッドの投稿を無視しました: post_id={}",
                post.id
            ));
            continue;
        };
        transaction.execute(
            "INSERT INTO posts(thread_id, number, name, trip, email, datetime_text, uid, body, source_present, legacy_post_id) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9)",
            params![thread_id, post.number, post.name, post.trip, post.email, post.datetime_text, post.uid, post.body, post.id],
        )?;
        let post_id = transaction.last_insert_rowid();
        post_id_map.insert(post.id, post_id);
        if post_by_legacy_key
            .insert((post.thread_id, post.number), post_id)
            .is_some()
        {
            conflicts.push(format!(
                "旧投稿番号が重複しています: {}#{}",
                post.thread_id, post.number
            ));
        }
        counts.posts += 1;
    }

    let number_by_legacy_post_id = snapshot
        .posts
        .iter()
        .map(|post| (post.id, post.number))
        .collect::<HashMap<_, _>>();
    for (source_legacy_id, destination_legacy_id) in &snapshot.anchors {
        let (Some(&source_id), Some(&destination_id), Some(&reference_number)) = (
            post_id_map.get(source_legacy_id),
            post_id_map.get(destination_legacy_id),
            number_by_legacy_post_id.get(destination_legacy_id),
        ) else {
            warnings.push(format!("参照先が存在しないアンカーを無視しました: {source_legacy_id}->{destination_legacy_id}"));
            continue;
        };
        counts.references += transaction.execute(
            "INSERT OR IGNORE INTO post_references(src_post_id, reference_number, dst_post_id) VALUES (?1, ?2, ?3)",
            params![source_id, reference_number, destination_id],
        )? as i64;
    }

    if !has_selected_json {
        import_range_episodes(
            transaction,
            snapshot,
            &post_by_legacy_key,
            &mut counts,
            warnings,
            conflicts,
        )?;
    } else {
        import_json_episodes(
            transaction,
            json_episodes,
            &post_by_legacy_key,
            &mut counts,
            warnings,
            conflicts,
        )?;
    }
    counts.raw_files = raw_objects.len() as i64;
    Ok(counts)
}

fn insert_legacy_document(
    transaction: &Transaction<'_>,
    thread: &LegacyThread,
    raw_by_name: &HashMap<String, &RawObject>,
) -> AppResult<Option<i64>> {
    let source_name = Path::new(&thread.source_path)
        .file_name()
        .map(|name| name.to_string_lossy().into_owned());
    let raw = source_name.as_ref().and_then(|name| raw_by_name.get(name));
    let url = format!("legacy://thread/{}", thread.id);
    transaction.execute(
        "INSERT INTO source_documents(source_index_id, url, anchor_text) VALUES (NULL, ?1, ?2)",
        params![url, thread.source_path],
    )?;
    let document_id = transaction.last_insert_rowid();
    if let Some(raw) = raw {
        let relative_path = format!("raw/objects/{}", raw.hash);
        transaction.execute(
            "INSERT INTO source_fetches(source_document_id, relative_path, sha256, http_status, content_type, charset, byte_length) VALUES (?1, ?2, ?3, 200, 'text/html', NULL, ?4)",
            params![document_id, relative_path, raw.hash, raw.byte_length as i64],
        )?;
        let fetch_id = transaction.last_insert_rowid();
        transaction.execute(
            "UPDATE source_documents SET latest_fetch_id=?1 WHERE id=?2",
            params![fetch_id, document_id],
        )?;
    }
    Ok(Some(document_id))
}

fn import_range_episodes(
    transaction: &Transaction<'_>,
    snapshot: &LegacySnapshot,
    post_by_legacy_key: &HashMap<(i64, i64), i64>,
    counts: &mut ImportCounts,
    warnings: &mut Vec<String>,
    conflicts: &mut Vec<String>,
) -> AppResult<()> {
    let thread_positions = snapshot
        .threads
        .iter()
        .enumerate()
        .map(|(index, thread)| {
            (
                thread.id,
                (
                    thread.display_order.is_none(),
                    thread.display_order.unwrap_or(i64::MAX),
                    thread.id,
                    index,
                ),
            )
        })
        .collect::<HashMap<_, _>>();
    let mut used_slugs = HashSet::new();
    let mut used_sequences = HashSet::new();
    for episode in &snapshot.range_episodes {
        let (Some(start_position), Some(end_position)) = (
            thread_positions.get(&episode.start_thread_id),
            thread_positions.get(&episode.end_thread_id),
        ) else {
            conflicts.push(format!(
                "範囲のスレッドがない旧エピソードを無視しました: id={}",
                episode.id
            ));
            continue;
        };
        let start = (*start_position, episode.start_number);
        let end = (*end_position, episode.end_number);
        if start > end {
            conflicts.push(format!(
                "開始・終了が逆転した旧エピソードを無視しました: id={}",
                episode.id
            ));
            continue;
        }
        let seq = unique_sequence(Some(episode.seq), &mut used_sequences);
        let slug = unique_slug(None, &episode.title, seq, &mut used_slugs);
        transaction.execute(
            "INSERT INTO episodes(seq, title, slug) VALUES (?1, ?2, ?3)",
            params![seq, episode.title, slug],
        )?;
        let episode_id = transaction.last_insert_rowid();
        let start_post = post_by_legacy_key.get(&(episode.start_thread_id, episode.start_number));
        let end_post = post_by_legacy_key.get(&(episode.end_thread_id, episode.end_number));
        if let (Some(start_post), Some(end_post)) = (start_post, end_post) {
            transaction.execute(
                "INSERT INTO episode_ranges(episode_id, start_post_id, end_post_id) VALUES (?1, ?2, ?3)",
                params![episode_id, start_post, end_post],
            )?;
        } else {
            warnings.push(format!(
                "旧エピソードの端点投稿が見つかりません: id={}",
                episode.id
            ));
        }
        let mut materialized = Vec::new();
        for post in &snapshot.posts {
            let Some(thread_position) = thread_positions.get(&post.thread_id) else {
                continue;
            };
            let position = (*thread_position, post.number);
            if position >= start && position <= end {
                if let Some(post_id) = post_by_legacy_key.get(&(post.thread_id, post.number)) {
                    materialized.push(*post_id);
                }
            }
        }
        insert_episode_posts(
            transaction,
            episode_id,
            materialized
                .into_iter()
                .enumerate()
                .map(|(index, post_id)| (post_id, true, false, index as i64 + 1, "{}".to_owned())),
            counts,
            conflicts,
        )?;
        counts.episodes += 1;
    }
    Ok(())
}

fn import_json_episodes(
    transaction: &Transaction<'_>,
    episodes: &[EpisodeInput],
    post_by_legacy_key: &HashMap<(i64, i64), i64>,
    counts: &mut ImportCounts,
    warnings: &mut Vec<String>,
    conflicts: &mut Vec<String>,
) -> AppResult<()> {
    let mut used_slugs = HashSet::new();
    let mut used_sequences = HashSet::new();
    for (index, episode) in episodes.iter().enumerate() {
        let seq = unique_sequence(episode.seq.or(Some(index as i64 + 1)), &mut used_sequences);
        let slug = unique_slug(
            episode.slug.as_deref(),
            &episode.title,
            seq,
            &mut used_slugs,
        );
        transaction.execute(
            "INSERT INTO episodes(seq, title, slug) VALUES (?1, ?2, ?3)",
            params![seq, episode.title, slug],
        )?;
        let episode_id = transaction.last_insert_rowid();
        let mapped = episode.posts.iter().filter_map(|post| {
            let Some(&post_id) = post_by_legacy_key.get(&(post.legacy_thread_id, post.number))
            else {
                warnings.push(format!(
                    "JSONの投稿が旧DBにありません: {}#{}",
                    post.legacy_thread_id, post.number
                ));
                return None;
            };
            Some((
                post_id,
                post.include,
                post.is_header,
                post.display_order,
                post.edits_json.clone(),
            ))
        });
        insert_episode_posts(transaction, episode_id, mapped, counts, conflicts)?;
        counts.episodes += 1;
    }
    Ok(())
}

fn insert_episode_posts<I>(
    transaction: &Transaction<'_>,
    episode_id: i64,
    posts: I,
    counts: &mut ImportCounts,
    conflicts: &mut Vec<String>,
) -> AppResult<()>
where
    I: IntoIterator<Item = (i64, bool, bool, i64, String)>,
{
    let mut inserted = HashSet::new();
    for (post_id, include, is_header, display_order, edits_json) in posts {
        if !inserted.insert(post_id) {
            conflicts.push(format!("同一エピソード内で投稿が重複しています: episode_id={episode_id}, post_id={post_id}"));
            continue;
        }
        transaction.execute(
            "INSERT INTO episode_posts(episode_id, post_id, display_order, include, is_header, origin, edits_json) VALUES (?1, ?2, ?3, ?4, ?5, 'legacy', ?6)",
            params![episode_id, post_id, display_order, i64::from(include), i64::from(is_header), edits_json],
        )?;
        counts.episode_posts += 1;
    }
    Ok(())
}

fn unique_sequence(requested: Option<i64>, used: &mut HashSet<i64>) -> i64 {
    let mut value = requested.unwrap_or(1).max(1);
    while !used.insert(value) {
        value += 1;
    }
    value
}

fn unique_slug(
    requested: Option<&str>,
    title: &str,
    sequence: i64,
    used: &mut HashSet<String>,
) -> String {
    let base = requested
        .map(sanitize_slug)
        .filter(|slug| !slug.is_empty())
        .unwrap_or_else(|| sanitize_slug(title));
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

fn sanitize_slug(value: &str) -> String {
    let mut output = String::new();
    let mut previous_separator = false;
    for character in value.trim().chars() {
        if character.is_alphanumeric() {
            output.push(character.to_ascii_lowercase());
            previous_separator = false;
        } else if !previous_separator {
            output.push('-');
            previous_separator = true;
        }
    }
    output.trim_matches('-').chars().take(96).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan_lists_json_without_selecting_it() {
        let root = tempfile::tempdir().expect("tempdir");
        fs::create_dir(root.path().join("005_episodes")).expect("dir");
        fs::write(
            root.path().join("005_episodes/001_序章.json"),
            r#"{"items":[{"thread_id":1,"number":1}]}"#,
        )
        .expect("json");

        let scan = scan_legacy_project(root.path()).expect("scan");
        assert_eq!(scan.json_candidates.len(), 1);
        assert_eq!(scan.json_candidates[0].episode_count, 1);
        assert_eq!(scan.json_candidates[0].post_count, 1);
    }

    #[test]
    fn viewer_selection_overrides_item_include_and_keeps_edits() {
        let root = tempfile::tempdir().expect("tempdir");
        let path = root.path().join("001_序章.json");
        fs::write(
            &path,
            r#"{"selection":[{"thread_id":3,"number":2}],"items":[{"thread_id":3,"number":1,"include":true},{"thread_id":3,"number":2,"header":true,"edits":{"body":"x"}}]}"#,
        )
        .expect("json");
        let mut warnings = Vec::new();
        let episodes = parse_episode_json(&path, &mut warnings).expect("parse");
        assert_eq!(episodes[0].posts.len(), 2);
        assert!(!episodes[0].posts[0].include);
        assert!(episodes[0].posts[1].include);
        assert!(episodes[0].posts[1].is_header);
        assert_eq!(episodes[0].posts[1].edits_json, r#"{"body":"x"}"#);
    }

    #[test]
    fn slug_is_stable_and_unique() {
        let mut used = HashSet::new();
        assert_eq!(unique_slug(None, "序 章", 1, &mut used), "序-章");
        assert_eq!(unique_slug(None, "序 章", 2, &mut used), "序-章-2");
    }

    #[test]
    fn imports_viewer_json_with_legacy_ids_references_and_raw_cas() {
        let temporary = tempfile::tempdir().expect("tempdir");
        let legacy_root = temporary.path().join("legacy");
        let target_root = temporary.path().join("target");
        fs::create_dir_all(legacy_root.join("001_raw_html_dl")).expect("raw directory");
        fs::create_dir_all(legacy_root.join("005_episodes")).expect("episode directory");
        fs::write(
            legacy_root.join("001_raw_html_dl/thread.html"),
            b"<html>raw</html>",
        )
        .expect("raw html");
        let legacy_db =
            Connection::open(legacy_root.join(LEGACY_DATABASE)).expect("legacy database");
        legacy_db
            .execute_batch(
                "CREATE TABLE threads (id INTEGER PRIMARY KEY, title TEXT NOT NULL, source_path TEXT NOT NULL, display_order INTEGER);
                 CREATE TABLE posts (id INTEGER PRIMARY KEY, thread_id INTEGER NOT NULL, number INTEGER NOT NULL, name TEXT, trip TEXT, email TEXT, datetime TEXT, uid TEXT, body TEXT NOT NULL);
                 CREATE TABLE anchors (src_post_id INTEGER NOT NULL, dst_post_id INTEGER NOT NULL);
                 CREATE TABLE episodes (id INTEGER PRIMARY KEY, seq INTEGER NOT NULL, title TEXT NOT NULL, start_thread_id INTEGER NOT NULL, start_number INTEGER NOT NULL, end_thread_id INTEGER NOT NULL, end_number INTEGER NOT NULL);",
            )
            .expect("legacy schema");
        legacy_db
            .execute(
                "INSERT INTO threads(id, title, source_path, display_order) VALUES (7, '旧スレッド', 'thread.html', 4)",
                [],
            )
            .expect("thread");
        legacy_db
            .execute_batch(
                "INSERT INTO posts(id, thread_id, number, body) VALUES (41, 7, 1, '>>2'), (42, 7, 2, '本文');
                 INSERT INTO anchors(src_post_id, dst_post_id) VALUES (41, 42);
                 INSERT INTO episodes(id, seq, title, start_thread_id, start_number, end_thread_id, end_number) VALUES (3, 1, '範囲', 7, 1, 7, 2);",
            )
            .expect("legacy content");
        drop(legacy_db);
        fs::write(
            legacy_root.join("005_episodes/001_選択.json"),
            r#"{"items":[{"thread_id":7,"number":1,"include":true,"header":true,"edits":{"body":"編集"}},{"thread_id":7,"number":2,"include":false}]}"#,
        )
        .expect("viewer json");

        fs::create_dir_all(target_root.join("raw/objects")).expect("target raw");
        let target = sqlite::open(&target_root).expect("target database");
        target
            .execute(
                "INSERT INTO project_meta(id, name, site_title) VALUES (1, '新規', '新規')",
                [],
            )
            .expect("project meta");
        drop(target);
        let state = AppState::default();
        state
            .set_project_root(Some(target_root.clone()))
            .expect("open target state");

        let result = import_legacy_project(&state, &legacy_root, &["005_episodes".to_owned()])
            .expect("import");
        assert_eq!(result.counts.threads, 1);
        assert_eq!(result.counts.posts, 2);
        assert_eq!(result.counts.references, 1);
        assert_eq!(result.counts.episodes, 1);
        assert_eq!(result.counts.episode_posts, 2);
        assert_eq!(result.counts.raw_files, 1);

        let imported = sqlite::open(&target_root).expect("imported db");
        let legacy_thread_id: i64 = imported
            .query_row("SELECT legacy_thread_id FROM threads", [], |row| row.get(0))
            .expect("thread id");
        let legacy_post_id: i64 = imported
            .query_row(
                "SELECT legacy_post_id FROM posts WHERE number=1",
                [],
                |row| row.get(0),
            )
            .expect("post id");
        let (header, include, edits): (i64, i64, String) = imported
            .query_row(
                "SELECT is_header, include, edits_json FROM episode_posts JOIN posts ON posts.id=episode_posts.post_id WHERE posts.number=1",
                [],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
            )
            .expect("episode post");
        assert_eq!(
            (legacy_thread_id, legacy_post_id, header, include),
            (7, 41, 1, 1)
        );
        assert_eq!(edits, r#"{"body":"編集"}"#);
        let (hash, _) =
            sha256_file(&legacy_root.join("001_raw_html_dl/thread.html")).expect("hash");
        assert!(target_root.join("raw/objects").join(hash).is_file());

        // JSON が存在していても選択しなければ、旧DBの範囲定義を展開する。
        let ranges_root = temporary.path().join("ranges-target");
        fs::create_dir_all(ranges_root.join("raw/objects")).expect("ranges raw");
        let ranges = sqlite::open(&ranges_root).expect("ranges database");
        ranges
            .execute(
                "INSERT INTO project_meta(id, name, site_title) VALUES (1, '新規', '新規')",
                [],
            )
            .expect("ranges meta");
        drop(ranges);
        let range_state = AppState::default();
        range_state
            .set_project_root(Some(ranges_root.clone()))
            .expect("open ranges state");
        let range_result =
            import_legacy_project(&range_state, &legacy_root, &[]).expect("range import");
        assert_eq!(range_result.counts.episodes, 1);
        assert_eq!(range_result.counts.episode_posts, 2);
    }
}
