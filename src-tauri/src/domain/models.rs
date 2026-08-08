use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ProjectInfo {
    pub id: i64,
    pub name: String,
    pub site_title: String,
    pub root_path: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceIndex {
    pub id: i64,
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

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct SourceDocumentSummary {
    pub id: i64,
    pub url: String,
    pub anchor_text: String,
    pub latest_fetch_id: Option<i64>,
    pub http_status: Option<i64>,
    pub fetched_at: Option<String>,
    pub error_text: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ThreadSummary {
    pub id: i64,
    pub title: String,
    pub display_order: i64,
    pub post_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PostView {
    pub id: i64,
    pub thread_id: i64,
    pub number: i64,
    pub name: Option<String>,
    pub trip: Option<String>,
    pub email: Option<String>,
    pub datetime_text: Option<String>,
    pub uid: Option<String>,
    pub body: String,
    pub source_present: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Page<T> {
    pub items: Vec<T>,
    pub total: i64,
    pub offset: i64,
    pub limit: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodeSummary {
    pub id: i64,
    pub seq: i64,
    pub title: String,
    pub slug: String,
    pub post_count: i64,
    pub included_count: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct EpisodePostView {
    pub episode_id: i64,
    pub post: PostView,
    pub display_order: i64,
    pub include: bool,
    pub is_header: bool,
    pub origin: String,
    pub edits_json: String,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ImportCounts {
    pub threads: i64,
    pub posts: i64,
    pub references: i64,
    pub episodes: i64,
    pub episode_posts: i64,
    pub raw_files: i64,
    pub warnings: i64,
    pub conflicts: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct BuildResult {
    pub build_run_id: i64,
    pub output_path: String,
    pub episode_count: i64,
    pub post_count: i64,
}
