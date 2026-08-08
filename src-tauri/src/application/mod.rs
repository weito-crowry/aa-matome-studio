//! ユースケースと処理フロー。

pub mod content;
pub mod export;
pub mod legacy;
pub mod project;
pub mod publish;
pub mod source;

use std::path::PathBuf;
use std::sync::RwLock;

use crate::domain::{AppError, AppResult};

/// 長寿命のDB接続は保持せず、現在のproject rootだけを共有する。
#[derive(Default)]
pub struct AppState {
    project_root: RwLock<Option<PathBuf>>,
}

impl AppState {
    pub fn project_root(&self) -> AppResult<PathBuf> {
        self.project_root
            .read()
            .map_err(|error| {
                AppError::with_details(
                    "state_lock_failed",
                    "アプリケーション状態を読み取れませんでした。",
                    error.to_string(),
                )
            })?
            .clone()
            .ok_or_else(AppError::no_project)
    }

    pub fn set_project_root(&self, root: Option<PathBuf>) -> AppResult<()> {
        *self.project_root.write().map_err(|error| {
            AppError::with_details(
                "state_lock_failed",
                "アプリケーション状態を更新できませんでした。",
                error.to_string(),
            )
        })? = root;
        Ok(())
    }
}
