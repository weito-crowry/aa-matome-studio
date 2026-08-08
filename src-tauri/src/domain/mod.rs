//! アプリケーション固有のデータモデルとルール。

pub mod error;
pub mod models;

pub use error::{AppError, AppResult};
pub use models::*;
