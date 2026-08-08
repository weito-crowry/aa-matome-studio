use std::fs;
use std::path::{Path, PathBuf};

use rusqlite::{params, OptionalExtension};

use crate::application::AppState;
use crate::domain::{AppError, AppResult, ProjectInfo};
use crate::infrastructure::sqlite::{self, DATABASE_FILE};

pub fn create_project(state: &AppState, root: &Path, name: &str) -> AppResult<ProjectInfo> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::new(
            "invalid_project_name",
            "プロジェクト名を入力してください。",
        ));
    }
    if root.join(DATABASE_FILE).exists() {
        return Err(AppError::new(
            "project_exists",
            "選択したフォルダーには既にプロジェクトがあります。",
        ));
    }

    fs::create_dir_all(root.join("raw").join("objects"))?;
    fs::create_dir_all(root.join("site"))?;
    fs::create_dir_all(root.join("exports"))?;
    let canonical_root = canonical_project_root(root)?;
    let connection = sqlite::open(&canonical_root)?;
    connection.execute(
        "INSERT INTO project_meta(id, name, site_title) VALUES (1, ?1, ?1)",
        [name],
    )?;
    state.set_project_root(Some(canonical_root.clone()))?;
    load_info(&connection, &canonical_root)
}

pub fn open_project(state: &AppState, root: &Path) -> AppResult<ProjectInfo> {
    let canonical_root = canonical_project_root(root)?;
    if !canonical_root.join(DATABASE_FILE).is_file() {
        return Err(AppError::new(
            "project_database_missing",
            "選択したフォルダーはaa-matome-studioプロジェクトではありません。",
        ));
    }
    let connection = sqlite::open(&canonical_root)?;
    let info = load_info(&connection, &canonical_root)?;
    state.set_project_root(Some(canonical_root))?;
    Ok(info)
}

pub fn current_project(state: &AppState) -> AppResult<Option<ProjectInfo>> {
    let root = match state.project_root() {
        Ok(root) => root,
        Err(error) if error.code == "project_not_open" => return Ok(None),
        Err(error) => return Err(error),
    };
    let connection = sqlite::open(&root)?;
    load_info(&connection, &root).map(Some)
}

pub fn close_project(state: &AppState) -> AppResult<()> {
    state.set_project_root(None)
}

pub fn update_site_title(state: &AppState, site_title: &str) -> AppResult<ProjectInfo> {
    let site_title = site_title.trim();
    if site_title.is_empty() {
        return Err(AppError::new(
            "invalid_site_title",
            "サイトタイトルを入力してください。",
        ));
    }
    let root = state.project_root()?;
    let connection = sqlite::open(&root)?;
    let changed = connection.execute(
        "UPDATE project_meta SET site_title=?1, updated_at=strftime('%Y-%m-%dT%H:%M:%fZ','now') WHERE id=1",
        [site_title],
    )?;
    if changed != 1 {
        return Err(AppError::new(
            "project_meta_missing",
            "プロジェクト情報が見つかりません。",
        ));
    }
    load_info(&connection, &root)
}

fn canonical_project_root(root: &Path) -> AppResult<PathBuf> {
    fs::create_dir_all(root)?;
    root.canonicalize().map_err(AppError::from)
}

fn load_info(connection: &rusqlite::Connection, root: &Path) -> AppResult<ProjectInfo> {
    connection
        .query_row(
            "SELECT id, name, site_title, created_at, updated_at FROM project_meta WHERE id=1",
            params![],
            |row| {
                Ok(ProjectInfo {
                    id: row.get(0)?,
                    name: row.get(1)?,
                    site_title: row.get(2)?,
                    root_path: root.to_string_lossy().into_owned(),
                    created_at: row.get(3)?,
                    updated_at: row.get(4)?,
                })
            },
        )
        .optional()?
        .ok_or_else(|| AppError::new("project_meta_missing", "プロジェクト情報が見つかりません。"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creates_reopens_and_updates_a_project() {
        let temporary = tempfile::tempdir().expect("temporary directory");
        let root = temporary.path().join("project");
        let state = AppState::default();
        let created = create_project(&state, &root, "テスト").expect("create project");
        assert_eq!(created.site_title, "テスト");
        assert!(root.join(DATABASE_FILE).is_file());
        assert!(root.join("raw/objects").is_dir());

        close_project(&state).expect("close project");
        assert!(current_project(&state).expect("read current").is_none());
        let opened = open_project(&state, &root).expect("open project");
        assert_eq!(opened.name, "テスト");
        let updated = update_site_title(&state, "公開タイトル").expect("update title");
        assert_eq!(updated.site_title, "公開タイトル");
    }
}
