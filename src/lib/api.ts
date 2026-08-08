import { invoke } from "@tauri-apps/api/core";
import type {
  AppError, BuildResult, DownloadReport, EpisodeFromRangeResult, EpisodePost, EpisodeSummary, ImportReport,
  IngestReport, JsonExportResult, JsonImportResult, LegacyScan, LinkPreview, Page, PostView, ProjectInfo, SourceConfig,
  SourceDocument, ThreadSummary,
} from "../types";

const call = <T>(command: string, args?: Record<string, unknown>) => invoke<T>(command, args);

export function toAppError(reason: unknown): AppError {
  if (typeof reason === "object" && reason !== null && "code" in reason && "message" in reason) return reason as AppError;
  return { code: "unexpected_error", message: "予期しないエラーが発生しました。", details: String(reason) };
}

export const api = {
  createProject: (rootPath: string, name: string) => call<ProjectInfo>("create_project", { rootPath, name }),
  openProject: (rootPath: string) => call<ProjectInfo>("open_project", { rootPath }),
  getProjectInfo: () => call<ProjectInfo | null>("get_project_info"),
  closeProject: () => call<void>("close_project"),
  updateSiteTitle: (siteTitle: string) => call<ProjectInfo>("update_site_title", { siteTitle }),
  previewSourceLinks: (config: SourceConfig) => call<LinkPreview[]>("preview_source_links", { request: config }),
  downloadSources: (config: SourceConfig) => call<DownloadReport>("download_sources", { request: config }),
  ingestSources: () => call<IngestReport>("ingest_sources"),
  downloadAndIngest: (config: SourceConfig) => call<DownloadReport>("download_and_ingest", { request: config }),
  listSourceDocuments: () => call<SourceDocument[]>("list_source_documents"),
  listThreads: (filter: string) => call<ThreadSummary[]>("list_threads", { request: { titleFilter: filter || null } }),
  reorderThreads: (threadIds: number[], filter: string) => call<void>("reorder_threads", { request: { orderedIds: threadIds, titleFilter: filter || null } }),
  listPosts: (threadId: number | null, query: string, offset: number, limit: number) => call<Page<PostView>>("list_posts", { request: { threadId, query, offset, limit } }),
  listEpisodes: () => call<EpisodeSummary[]>("list_episodes"),
  createEpisode: (title: string, slug: string) => call<EpisodeSummary>("create_episode", { request: { seq: null, title, slug } }),
  updateEpisode: (id: number, title: string, slug: string) => call<EpisodeSummary>("update_episode", { request: { id, seq: null, title, slug } }),
  deleteEpisode: (id: number) => call<void>("delete_episode", { episodeId: id }),
  reorderEpisodes: (episodeIds: number[]) => call<void>("reorder_episodes", { request: { orderedIds: episodeIds } }),
  createEpisodeRange: (title: string, slug: string, startPostId: number, endPostId: number) => call<EpisodeFromRangeResult>("create_episode_range", { request: { seq: null, title, slug, startPostId, endPostId } }),
  listEpisodePosts: (episodeId: number, offset = 0, limit = 200) => call<Page<EpisodePost>>("list_episode_posts", { request: { episodeId, offset, limit } }),
  addEpisodePost: (episodeId: number, postId: number) => call<void>("add_episode_source_post", { request: { episodeId, postId, include: null, isHeader: null } }),
  deleteEpisodePost: (episodeId: number, postId: number) => call<void>("delete_episode_post", { request: { episodeId, postId } }),
  reorderEpisodePosts: (episodeId: number, postIds: number[]) => call<void>("reorder_episode_posts", { request: { episodeId, orderedPostIds: postIds } }),
  updateEpisodePost: (episodeId: number, postId: number, include: boolean, isHeader: boolean, editsJson: string | null = null) => call<void>("update_episode_post", { request: { episodeId, postId, include, isHeader, editsJson } }),
  bulkEpisodePosts: (episodeId: number | null, field: "uid" | "name", value: string, scope: "current" | "all", include: boolean) => call<{ matched: number; changed: number }>("bulk_update_episode_posts", { request: { episodeId, field, query: value, scope, include } }),
  scanLegacy: (legacyRoot: string) => call<LegacyScan>("scan_legacy_project", { request: { legacyRoot } }),
  importLegacy: (legacyRoot: string, projectRoot: string, name: string, jsonSource: string | null) => call<ImportReport>("import_legacy_project", { request: { legacyRoot, projectRoot, name, jsonSource } }),
  buildSite: () => call<BuildResult>("build_site"),
  previewSite: () => call<BuildResult>("preview_site"),
  exportEpisodesJson: () => call<JsonExportResult>("export_episodes_json"),
  importEpisodesJson: (inputPath: string) => call<JsonImportResult>("import_episodes_json", { inputPath }),
};
