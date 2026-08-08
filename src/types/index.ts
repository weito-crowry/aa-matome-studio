export type PageKey = "project" | "sources" | "threads" | "episodes" | "publish";

export interface AppError { code: string; message: string; details?: string }
export interface ProjectInfo { id: number; name: string; siteTitle: string; rootPath: string; createdAt: string; updatedAt: string }
export interface SourceConfig {
  id?: number; url: string; sameDomain: boolean; includeUrlPattern: string; excludeUrlPattern: string;
  includeTextPattern: string; excludeTextPattern: string; ignoreCaseText: boolean; maxLinks: number | null; delayMs: number;
}
export interface LinkPreview { url: string; anchorText: string }
export interface SourceDocument { id: number; url: string; anchorText: string; latestFetchId: number | null; httpStatus: number | null; fetchedAt: string | null; errorText: string | null }
export interface SourceFetchOutcome { sourceDocumentId: number; url: string; anchorText: string; httpStatus: number | null; isHtml: boolean; savedRelativePath: string | null; errorText: string | null }
export interface SourceIngestResult { sourceDocumentId: number; threadId: number; posts: number; references: number }
export interface DownloadReport { sourceIndexId: number; indexHttpStatus: number; discoveredLinks: number; selectedLinks: number; fetchedHtml: number; failedOrSkipped: number; fetches: SourceFetchOutcome[]; ingests: SourceIngestResult[] }
export interface IngestReport { documents: number; threads: number; posts: number; references: number; warnings: string[] }
export interface ThreadSummary { id: number; title: string; displayOrder: number; postCount: number }
export interface PostView { id: number; threadId: number; number: number; name: string | null; trip: string | null; email: string | null; datetimeText: string | null; uid: string | null; body: string; sourcePresent: boolean }
export interface Page<T> { items: T[]; total: number; offset: number; limit: number }
export interface EpisodeSummary { id: number; seq: number; title: string; slug: string; postCount: number; includedCount: number }
export interface EpisodePost { episodeId: number; post: PostView; displayOrder: number; include: boolean; isHeader: boolean; origin: string; editsJson: string }
export interface EpisodeFromRangeResult { episode: EpisodeSummary; range: { episodeId: number; startPostId: number; endPostId: number; materializedCount: number } }
export interface LegacyCandidate { path: string; relativePath: string; directory: string; format: string; episodeCount: number; postCount: number; valid: boolean; warning: string | null }
export interface ImportCounts { threads: number; posts: number; references: number; episodes: number; episodePosts: number; rawFiles: number; warnings: number; conflicts: number }
export interface LegacyScan { legacyRoot: string; databasePath: string | null; rawHtmlPath: string | null; detectedDirectories: string[]; jsonCandidates: LegacyCandidate[]; counts: ImportCounts; warnings: string[] }
export interface ImportReport { counts: ImportCounts; warnings: string[]; conflicts: string[] }
export interface BuildResult { buildRunId: number; outputPath: string; episodeCount: number; postCount: number }
export interface JsonExportResult { outputPath: string; episodes: number; posts: number }
export interface JsonImportResult { episodes: number; posts: number; warnings: string[] }

export interface PageProps {
  project: ProjectInfo | null;
  run: <T>(label: string, task: () => Promise<T>) => Promise<T>;
  setNotice: (message: string) => void;
  setError: (error: AppError | null) => void;
}
