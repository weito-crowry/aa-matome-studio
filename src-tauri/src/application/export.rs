use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, OptionalExtension, TransactionBehavior};
use serde::Serialize;
use serde_json::{json, Value};

use crate::application::AppState;
use crate::domain::{AppError, AppResult};
use crate::infrastructure::sqlite;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonExportResult {
    pub output_path: String,
    pub episodes: i64,
    pub posts: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct JsonImportResult {
    pub episodes: i64,
    pub posts: i64,
    pub warnings: Vec<String>,
}

/// SQLiteの現在状態を交換用JSONとしてexports/へ書き出す。
pub fn export_episodes_json(state: &AppState) -> AppResult<JsonExportResult> {
    let root = state.project_root()?;
    let connection = sqlite::open(&root)?;
    let project: (String, String) = connection.query_row(
        "SELECT name, site_title FROM project_meta WHERE id=1",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    let mut episode_statement =
        connection.prepare("SELECT id, seq, title, slug FROM episodes ORDER BY seq, id")?;
    let episode_rows = episode_statement.query_map([], |row| {
        Ok((
            row.get::<_, i64>(0)?,
            row.get::<_, i64>(1)?,
            row.get::<_, String>(2)?,
            row.get::<_, String>(3)?,
        ))
    })?;
    let mut episodes = Vec::new();
    let mut post_count = 0_i64;
    for episode_row in episode_rows {
        let (id, seq, title, slug) = episode_row?;
        let mut post_statement = connection.prepare(
            "SELECT COALESCE(t.legacy_thread_id, p.thread_id), p.number,
                    ep.display_order, ep.include, ep.is_header, ep.origin, ep.edits_json,
                    t.title, sd.url
             FROM episode_posts ep JOIN posts p ON p.id=ep.post_id JOIN threads t ON t.id=p.thread_id
             LEFT JOIN source_documents sd ON sd.id=t.source_document_id
             WHERE ep.episode_id=?1 ORDER BY ep.display_order, p.id",
        )?;
        let post_rows = post_statement.query_map(params![id], |row| {
            let edits: String = row.get(6)?;
            Ok(json!({
                "post_uid": format!("{}#{}", row.get::<_, i64>(0)?, row.get::<_, i64>(1)?),
                "thread_id": row.get::<_, i64>(0)?,
                "thread_title": row.get::<_, String>(7)?,
                "source_url": row.get::<_, Option<String>>(8)?,
                "number": row.get::<_, i64>(1)?,
                "display_order": row.get::<_, i64>(2)?,
                "include": row.get::<_, bool>(3)?,
                "header": row.get::<_, bool>(4)?,
                "origin": row.get::<_, String>(5)?,
                "edits": serde_json::from_str::<Value>(&edits).unwrap_or_else(|_| json!({})),
            }))
        })?;
        let posts = post_rows.collect::<Result<Vec<_>, _>>()?;
        post_count += posts.len() as i64;
        episodes
            .push(json!({ "id": id, "seq": seq, "title": title, "slug": slug, "posts": posts }));
    }
    let episode_count = episodes.len() as i64;
    let document = json!({
        "version": 1,
        "project_name": project.0,
        "site_title": project.1,
        "episodes": episodes,
    });
    let output_directory = root.join("exports");
    fs::create_dir_all(&output_directory)?;
    let output = output_directory.join("episodes.json");
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temporary = output_directory.join(format!(".episodes-{}-{nonce}.tmp", std::process::id()));
    let encoded = serde_json::to_vec_pretty(&document).map_err(|error| {
        AppError::with_details(
            "json_export_failed",
            "JSONを書き出せませんでした。",
            error.to_string(),
        )
    })?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temporary)?;
    file.write_all(&encoded)?;
    file.sync_all()?;
    drop(file);
    replace_file(&temporary, &output)?;
    Ok(JsonExportResult {
        output_path: output.to_string_lossy().into_owned(),
        episodes: episode_count,
        posts: post_count,
    })
}

/// export形式または互換manifestの編集状態を現在のSQLiteへ取り込む。
pub fn import_episodes_json(state: &AppState, input_path: &Path) -> AppResult<JsonImportResult> {
    let bytes = fs::read(input_path)?;
    let document: Value = serde_json::from_slice(&bytes).map_err(|error| {
        AppError::with_details(
            "json_import_invalid",
            "JSONを読み込めませんでした。",
            error.to_string(),
        )
    })?;
    let episodes = document
        .get("episodes")
        .and_then(Value::as_array)
        .ok_or_else(|| {
            AppError::new(
                "json_import_invalid",
                "episodes配列を含むJSONを選択してください。",
            )
        })?;
    let root = state.project_root()?;
    let mut connection = sqlite::open(&root)?;
    let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let mut imported_episodes = 0_i64;
    let mut imported_posts = 0_i64;
    let mut warnings = Vec::new();
    for episode in episodes {
        let object = episode.as_object().ok_or_else(|| {
            AppError::new("json_import_invalid", "episode要素がobjectではありません。")
        })?;
        let title = object
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or("無題")
            .trim();
        let slug = object
            .get("slug")
            .and_then(Value::as_str)
            .ok_or_else(|| AppError::new("json_import_invalid", "episode slugがありません。"))?
            .trim();
        if slug.is_empty() {
            return Err(AppError::new(
                "json_import_invalid",
                "episode slugが空です。",
            ));
        }
        let requested_seq = object.get("seq").and_then(Value::as_i64).unwrap_or(0);
        let episode_id = transaction
            .query_row("SELECT id FROM episodes WHERE slug=?1", [slug], |row| {
                row.get::<_, i64>(0)
            })
            .optional()?;
        let episode_id = match episode_id {
            Some(id) => {
                transaction.execute("UPDATE episodes SET title=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=?2", params![title, id])?;
                id
            }
            None => {
                let seq = if requested_seq > 0 {
                    requested_seq
                } else {
                    transaction.query_row(
                        "SELECT COALESCE(MAX(seq),0)+1 FROM episodes",
                        [],
                        |row| row.get(0),
                    )?
                };
                transaction
                    .execute(
                        "INSERT INTO episodes(seq,title,slug) VALUES(?1,?2,?3)",
                        params![seq, title, slug],
                    )
                    .map_err(|error| {
                        AppError::with_details(
                            "json_import_episode_conflict",
                            "episodeのseqまたはslugが既存データと競合しました。",
                            error.to_string(),
                        )
                    })?;
                transaction.last_insert_rowid()
            }
        };
        imported_episodes += 1;
        let posts = object
            .get("posts")
            .and_then(Value::as_array)
            .ok_or_else(|| {
                AppError::new("json_import_invalid", "episode postsが配列ではありません。")
            })?;
        for (index, post) in posts.iter().enumerate() {
            let Some(post) = post.as_object() else {
                warnings.push(format!("{slug}: objectでない投稿を無視しました"));
                continue;
            };
            let number = post.get("number").and_then(Value::as_i64).unwrap_or(0);
            let external_thread_id = post.get("thread_id").and_then(Value::as_i64);
            let internal_thread_id = post.get("internal_thread_id").and_then(Value::as_i64);
            let thread_title = post.get("thread_title").and_then(Value::as_str);
            let source_url = post.get("source_url").and_then(Value::as_str);
            let Some(thread_id) = resolve_thread_id(
                &transaction,
                internal_thread_id,
                external_thread_id,
                thread_title,
                source_url,
            )?
            else {
                warnings.push(format!(
                    "{slug}: thread={external_thread_id:?} #{} が見つかりません",
                    number
                ));
                continue;
            };
            let post_id = transaction
                .query_row(
                    "SELECT id FROM posts WHERE thread_id=?1 AND number=?2",
                    params![thread_id, number],
                    |row| row.get::<_, i64>(0),
                )
                .optional()?;
            let Some(post_id) = post_id else {
                warnings.push(format!(
                    "{slug}: thread={thread_id} #{number} が見つかりません"
                ));
                continue;
            };
            let display_order = post
                .get("display_order")
                .and_then(Value::as_i64)
                .unwrap_or(index as i64 + 1);
            let include = post.get("include").and_then(Value::as_bool).unwrap_or(true);
            let is_header = post
                .get("header")
                .or_else(|| post.get("is_header"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let origin = post
                .get("origin")
                .and_then(Value::as_str)
                .filter(|value| matches!(*value, "range" | "manual" | "legacy"))
                .unwrap_or("manual");
            let edits = post
                .get("edits")
                .filter(|value| value.is_object())
                .cloned()
                .unwrap_or_else(|| json!({}));
            transaction.execute(
                "INSERT INTO episode_posts(episode_id,post_id,display_order,include,is_header,origin,edits_json)
                 VALUES(?1,?2,?3,?4,?5,?6,?7)
                 ON CONFLICT(episode_id,post_id) DO UPDATE SET display_order=excluded.display_order, include=excluded.include, is_header=excluded.is_header, origin=excluded.origin, edits_json=excluded.edits_json, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now')",
                params![episode_id, post_id, display_order, include, is_header, origin, edits.to_string()],
            )?;
            imported_posts += 1;
        }
    }
    transaction.commit()?;
    Ok(JsonImportResult {
        episodes: imported_episodes,
        posts: imported_posts,
        warnings,
    })
}

fn resolve_thread_id(
    connection: &rusqlite::Connection,
    internal: Option<i64>,
    external: Option<i64>,
    title: Option<&str>,
    source_url: Option<&str>,
) -> AppResult<Option<i64>> {
    if let Some(url) = source_url {
        let found = connection
            .query_row(
                "SELECT t.id FROM threads t JOIN source_documents d ON d.id=t.source_document_id
                 WHERE d.url=?1 AND (?2 IS NULL OR t.title=?2)",
                params![url, title],
                |row| row.get(0),
            )
            .optional()?;
        if found.is_some() {
            return Ok(found);
        }
    }
    if let Some(id) = external {
        let legacy = connection
            .query_row(
                "SELECT id FROM threads WHERE legacy_thread_id=?1 AND (?2 IS NULL OR title=?2)",
                params![id, title],
                |row| row.get(0),
            )
            .optional()?;
        if legacy.is_some() {
            return Ok(legacy);
        }
    }
    // 旧exportとの同一プロジェクト再importだけを救済する。異なるlegacy IDを持つ
    // 内部行IDへフォールバックすると、別プロジェクトで静かな誤対応になる。
    if let (Some(internal), Some(external), Some(title)) = (internal, external, title) {
        if internal == external {
            return connection
                .query_row(
                    "SELECT id FROM threads WHERE id=?1 AND legacy_thread_id IS NULL AND title=?2",
                    params![internal, title],
                    |row| row.get(0),
                )
                .optional()
                .map_err(AppError::from);
        }
    }
    Ok(None)
}

fn replace_file(temporary: &Path, output: &Path) -> AppResult<()> {
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let backup = output.with_extension(format!("json.{nonce}.backup"));
    if output.exists() {
        fs::rename(output, &backup)?;
    }
    if let Err(error) = fs::rename(temporary, output) {
        if backup.exists() {
            if let Err(restore_error) = fs::rename(&backup, output) {
                return Err(AppError::with_details(
                    "json_export_restore_failed",
                    "JSONの置換と旧ファイルの復元に失敗しました。",
                    format!(
                        "replace={error}; restore={restore_error}; backup={}",
                        backup.display()
                    ),
                ));
            }
        }
        return Err(error.into());
    }
    if backup.exists() {
        fs::remove_file(backup)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::application::project;

    #[test]
    fn exports_current_episode_edit_state() {
        let temporary = tempfile::tempdir().expect("tempdir");
        let state = AppState::default();
        project::create_project(&state, temporary.path(), "export").expect("project");
        let connection = sqlite::open(temporary.path()).expect("database");
        connection.execute("INSERT INTO threads(id,title,display_order,legacy_thread_id) VALUES(1,'thread',1,7)", []).expect("thread");
        connection
            .execute(
                "INSERT INTO posts(id,thread_id,number,body) VALUES(1,1,1,'body')",
                [],
            )
            .expect("post");
        connection
            .execute(
                "INSERT INTO episodes(id,seq,title,slug) VALUES(1,1,'ep','ep-001')",
                [],
            )
            .expect("episode");
        connection.execute("INSERT INTO episode_posts(episode_id,post_id,display_order,include,is_header,origin,edits_json) VALUES(1,1,1,0,1,'manual','{\"body\":\"edited\"}')", []).expect("episode post");
        drop(connection);
        let result = export_episodes_json(&state).expect("export");
        assert_eq!(result.posts, 1);
        let text = fs::read_to_string(&result.output_path).expect("read export");
        assert!(text.contains("\"include\": false"));
        assert!(text.contains("\"header\": true"));
        assert!(text.contains("\"edited\""));
        assert!(text.contains("\"thread_id\": 7"));

        let imported =
            import_episodes_json(&state, Path::new(&result.output_path)).expect("reimport");
        assert_eq!(imported.episodes, 1);
        assert_eq!(imported.posts, 1);

        // 別DBで内部ID=1が衝突しても、legacy ID=7のスレッドを優先する。
        let target_root = temporary.path().join("target");
        let target_state = AppState::default();
        project::create_project(&target_state, &target_root, "target").expect("target project");
        let target = sqlite::open(&target_root).expect("target database");
        target.execute("INSERT INTO threads(id,title,display_order,legacy_thread_id) VALUES(1,'wrong',1,99),(2,'thread',2,7)", []).expect("target threads");
        target.execute("INSERT INTO posts(id,thread_id,number,body) VALUES(10,1,1,'wrong'),(20,2,1,'right')", []).expect("target posts");
        drop(target);
        let imported = import_episodes_json(&target_state, Path::new(&result.output_path))
            .expect("cross database import");
        assert_eq!(imported.posts, 1);
        let target = sqlite::open(&target_root).expect("target database");
        let selected_post: i64 = target
            .query_row("SELECT post_id FROM episode_posts", [], |row| row.get(0))
            .expect("selected post");
        assert_eq!(selected_post, 20);
    }
}
