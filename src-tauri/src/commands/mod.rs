//! Tauri IPC の境界。SQLや業務ルールはここへ置かない。

use std::path::Path;

use serde::{Deserialize, Serialize};
use tauri::{Emitter, State, Window};

use crate::application::{content, export, legacy, project, publish, source, AppState};
use crate::domain::{AppError, AppResult, ProjectInfo, SourceDocumentSummary, SourceIndex};
use crate::infrastructure::sqlite::DATABASE_FILE;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct IngestSummary {
    pub documents: i64,
    pub threads: i64,
    pub posts: i64,
    pub references: i64,
    pub warnings: Vec<String>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyScanRequest {
    pub legacy_root: String,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LegacyImportRequest {
    pub legacy_root: String,
    pub project_root: String,
    pub name: String,
    pub json_source: Option<String>,
}

#[tauri::command]
pub fn create_project(
    state: State<'_, AppState>,
    root_path: String,
    name: String,
) -> AppResult<ProjectInfo> {
    project::create_project(&state, Path::new(&root_path), &name)
}

#[tauri::command]
pub fn open_project(state: State<'_, AppState>, root_path: String) -> AppResult<ProjectInfo> {
    project::open_project(&state, Path::new(&root_path))
}

#[tauri::command]
pub fn get_project_info(state: State<'_, AppState>) -> AppResult<Option<ProjectInfo>> {
    project::current_project(&state)
}

#[tauri::command]
pub fn close_project(state: State<'_, AppState>) -> AppResult<()> {
    project::close_project(&state)
}

#[tauri::command]
pub fn update_site_title(state: State<'_, AppState>, site_title: String) -> AppResult<ProjectInfo> {
    project::update_site_title(&state, &site_title)
}

#[tauri::command]
pub fn save_source_index(
    state: State<'_, AppState>,
    request: source::SourceIndexInput,
) -> AppResult<SourceIndex> {
    source::save_source_index(&state, request)
}

#[tauri::command]
pub fn list_source_indexes(state: State<'_, AppState>) -> AppResult<Vec<SourceIndex>> {
    source::list_source_indexes(&state)
}

#[tauri::command]
pub fn delete_source_index(state: State<'_, AppState>, source_index_id: i64) -> AppResult<()> {
    source::delete_source_index(&state, source_index_id)
}

#[tauri::command]
pub async fn preview_source_links(
    state: State<'_, AppState>,
    request: source::SourceIndexInput,
) -> AppResult<Vec<source::SourceLinkPreview>> {
    source::preview_source_configuration(&state, request).await
}

#[tauri::command]
pub async fn download_sources(
    window: Window,
    state: State<'_, AppState>,
    request: source::SourceIndexInput,
) -> AppResult<source::SourceDownloadResult> {
    let index = source::save_source_index(&state, request)?;
    source::download_source_index_with_progress(
        &state,
        source::SourceDownloadInput {
            source_index_id: index.id,
            user_agent: None,
            ingest_after_download: false,
        },
        |progress| {
            let _ = window.emit("download-progress", progress);
        },
    )
    .await
}

#[tauri::command]
pub fn ingest_sources(state: State<'_, AppState>) -> AppResult<IngestSummary> {
    let indexes = source::list_source_indexes(&state)?;
    let mut results = Vec::new();
    for index in indexes {
        results.extend(source::ingest_source_index(&state, index.id)?);
    }
    Ok(IngestSummary {
        documents: results.len() as i64,
        threads: results
            .iter()
            .map(|item| item.thread_id)
            .collect::<std::collections::HashSet<_>>()
            .len() as i64,
        posts: results.iter().map(|item| item.posts).sum(),
        references: results.iter().map(|item| item.references).sum(),
        warnings: Vec::new(),
    })
}

#[tauri::command]
pub async fn download_and_ingest(
    window: Window,
    state: State<'_, AppState>,
    request: source::SourceIndexInput,
) -> AppResult<source::SourceDownloadResult> {
    let index = source::save_source_index(&state, request)?;
    source::download_source_index_with_progress(
        &state,
        source::SourceDownloadInput {
            source_index_id: index.id,
            user_agent: None,
            ingest_after_download: true,
        },
        |progress| {
            let _ = window.emit("download-progress", progress);
        },
    )
    .await
}

#[tauri::command]
pub fn list_source_documents(state: State<'_, AppState>) -> AppResult<Vec<SourceDocumentSummary>> {
    source::list_all_source_documents(&state)
}

#[tauri::command]
pub fn list_threads(
    state: State<'_, AppState>,
    request: content::ThreadListRequest,
) -> AppResult<Vec<crate::domain::ThreadSummary>> {
    content::list_threads(&state, request)
}
#[tauri::command]
pub fn reorder_threads(
    state: State<'_, AppState>,
    request: content::ThreadReorderRequest,
) -> AppResult<Vec<crate::domain::ThreadSummary>> {
    content::reorder_threads(&state, request)
}
#[tauri::command]
pub fn list_posts(
    state: State<'_, AppState>,
    request: content::PostListRequest,
) -> AppResult<crate::domain::Page<crate::domain::PostView>> {
    content::list_posts(&state, request)
}
#[tauri::command]
pub fn list_episodes(state: State<'_, AppState>) -> AppResult<Vec<crate::domain::EpisodeSummary>> {
    content::list_episodes(&state)
}
#[tauri::command]
pub fn create_episode(
    state: State<'_, AppState>,
    request: content::EpisodeCreateRequest,
) -> AppResult<crate::domain::EpisodeSummary> {
    content::create_episode(&state, request)
}
#[tauri::command]
pub fn update_episode(
    state: State<'_, AppState>,
    request: content::EpisodeUpdateRequest,
) -> AppResult<crate::domain::EpisodeSummary> {
    content::update_episode(&state, request)
}
#[tauri::command]
pub fn delete_episode(state: State<'_, AppState>, episode_id: i64) -> AppResult<()> {
    content::delete_episode(&state, episode_id)
}
#[tauri::command]
pub fn reorder_episodes(
    state: State<'_, AppState>,
    request: content::EpisodeReorderRequest,
) -> AppResult<Vec<crate::domain::EpisodeSummary>> {
    content::reorder_episodes(&state, request)
}
#[tauri::command]
pub fn create_episode_range(
    state: State<'_, AppState>,
    request: content::EpisodeFromRangeCreateRequest,
) -> AppResult<content::EpisodeFromRangeCreateResult> {
    content::create_episode_from_range(&state, request)
}
#[tauri::command]
pub fn add_episode_source_post(
    state: State<'_, AppState>,
    request: content::EpisodeSourcePostAddRequest,
) -> AppResult<crate::domain::EpisodePostView> {
    content::add_episode_source_post(&state, request)
}
#[tauri::command]
pub fn delete_episode_post(
    state: State<'_, AppState>,
    request: content::EpisodePostDeleteRequest,
) -> AppResult<()> {
    content::delete_episode_post(&state, request)
}
#[tauri::command]
pub fn list_episode_posts(
    state: State<'_, AppState>,
    request: content::EpisodePostListRequest,
) -> AppResult<crate::domain::Page<crate::domain::EpisodePostView>> {
    content::list_episode_posts(&state, request)
}
#[tauri::command]
pub fn reorder_episode_posts(
    state: State<'_, AppState>,
    request: content::EpisodePostReorderRequest,
) -> AppResult<()> {
    content::reorder_episode_posts(&state, request)
}
#[tauri::command]
pub fn update_episode_post(
    state: State<'_, AppState>,
    request: content::EpisodePostUpdateRequest,
) -> AppResult<crate::domain::EpisodePostView> {
    content::update_episode_post(&state, request)
}
#[tauri::command]
pub fn bulk_update_episode_posts(
    state: State<'_, AppState>,
    request: content::BulkEpisodePostUpdateRequest,
) -> AppResult<content::BulkEpisodePostUpdateResult> {
    content::bulk_update_episode_posts(&state, request)
}

#[tauri::command]
pub fn scan_legacy_project(request: LegacyScanRequest) -> AppResult<legacy::LegacyScanResult> {
    legacy::scan_legacy_project(Path::new(&request.legacy_root))
}

#[tauri::command]
pub fn import_legacy_project(
    state: State<'_, AppState>,
    request: LegacyImportRequest,
) -> AppResult<legacy::LegacyImportResult> {
    // 旧DBとJSON選択を先に検証し、入力不備で空プロジェクトを残さない。
    let scan = legacy::scan_legacy_project(Path::new(&request.legacy_root))?;
    if scan.database_path.is_none() {
        return Err(AppError::new(
            "legacy_database_missing",
            "旧プロジェクトに shitaraba.db が見つかりません。",
        ));
    }
    if let Some(selected) = request.json_source.as_deref() {
        let selected = Path::new(selected).canonicalize().map_err(AppError::from)?;
        let valid = scan.json_candidates.iter().any(|candidate| {
            candidate.valid
                && Path::new(&candidate.path)
                    .canonicalize()
                    .is_ok_and(|path| path == selected)
        });
        if !valid {
            return Err(AppError::new(
                "legacy_json_not_selected_candidate",
                "スキャンで検証済みのJSONフォルダーを選択してください。",
            ));
        }
    }
    let previous_root = state.project_root().ok();
    let target = Path::new(&request.project_root);
    if target.join(DATABASE_FILE).is_file() {
        project::open_project(&state, target)?;
    } else {
        project::create_project(&state, target, &request.name)?;
    }
    let selected = request.json_source.into_iter().collect::<Vec<_>>();
    match legacy::import_legacy_project(&state, Path::new(&request.legacy_root), &selected) {
        Ok(result) => Ok(result),
        Err(error) => {
            state.set_project_root(previous_root)?;
            Err(error)
        }
    }
}

#[tauri::command]
pub fn build_site(state: State<'_, AppState>) -> AppResult<crate::domain::BuildResult> {
    publish::publish_site(&state)
}
#[tauri::command]
pub fn preview_site(state: State<'_, AppState>) -> AppResult<crate::domain::BuildResult> {
    publish::build_preview_site(&state)
}
#[tauri::command]
pub fn published_site_path(state: State<'_, AppState>) -> AppResult<String> {
    publish::published_site_path(&state)
}

#[tauri::command]
pub fn export_episodes_json(state: State<'_, AppState>) -> AppResult<export::JsonExportResult> {
    export::export_episodes_json(&state)
}

#[tauri::command]
pub fn import_episodes_json(
    state: State<'_, AppState>,
    input_path: String,
) -> AppResult<export::JsonImportResult> {
    export::import_episodes_json(&state, Path::new(&input_path))
}
