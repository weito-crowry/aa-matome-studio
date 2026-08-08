import { useCallback, useEffect, useMemo, useState } from "react";
import { api, toAppError } from "../lib/api";
import type { EpisodePost, EpisodeSummary, Page, PageProps, PostView, ThreadSummary } from "../types";
import { PostList } from "../components/PostList";
import { SortableList } from "../components/SortableList";

const emptyPosts: Page<PostView> = { items: [], total: 0, offset: 0, limit: 100 };
const emptyComposition: Page<EpisodePost> = { items: [], total: 0, offset: 0, limit: 200 };

export function EpisodesPage({ run, setNotice, setError }: PageProps) {
  const [episodes, setEpisodes] = useState<EpisodeSummary[]>([]);
  const [episodeId, setEpisodeId] = useState<number | null>(null);
  const [composition, setComposition] = useState(emptyComposition);
  const [compositionOffset, setCompositionOffset] = useState(0);
  const [threads, setThreads] = useState<ThreadSummary[]>([]);
  const [threadId, setThreadId] = useState<number | null>(null);
  const [source, setSource] = useState(emptyPosts);
  const [sourceOffset, setSourceOffset] = useState(0);
  const [sourceQuery, setSourceQuery] = useState("");
  const [rangeStart, setRangeStart] = useState<PostView | null>(null);
  const [rangeEnd, setRangeEnd] = useState<PostView | null>(null);
  const [title, setTitle] = useState("");
  const [slug, setSlug] = useState("");
  const [bulkField, setBulkField] = useState<"uid" | "name">("uid");
  const [bulkValue, setBulkValue] = useState("");
  const [bulkScope, setBulkScope] = useState<"current" | "all">("current");

  const selectedEpisode = episodes.find((item) => item.id === episodeId) ?? null;
  const loadEpisodes = useCallback(async () => { try { const rows = await api.listEpisodes(); setEpisodes(rows); setEpisodeId((current) => current && rows.some((row) => row.id === current) ? current : rows[0]?.id ?? null); } catch (reason) { setError(toAppError(reason)); } }, [setError]);
  const loadComposition = useCallback(async () => { try { setComposition(episodeId ? await api.listEpisodePosts(episodeId, compositionOffset, 200) : emptyComposition); } catch (reason) { setError(toAppError(reason)); } }, [episodeId, compositionOffset, setError]);
  useEffect(() => { void loadEpisodes(); api.listThreads("").then((rows) => { setThreads(rows); setThreadId(rows[0]?.id ?? null); }).catch((reason) => setError(toAppError(reason))); }, [loadEpisodes, setError]);
  useEffect(() => { void loadComposition(); }, [loadComposition]);
  useEffect(() => { setCompositionOffset(0); }, [episodeId]);
  useEffect(() => { setSourceOffset(0); }, [threadId, sourceQuery]);
  useEffect(() => { if (threadId === null) { setSource(emptyPosts); return; } api.listPosts(threadId, sourceQuery, sourceOffset, 100).then(setSource).catch((reason) => setError(toAppError(reason))); }, [threadId, sourceQuery, sourceOffset, setError]);
  useEffect(() => { setTitle(selectedEpisode?.title ?? ""); setSlug(selectedEpisode?.slug ?? ""); }, [selectedEpisode?.id, selectedEpisode?.title, selectedEpisode?.slug]);

  const headers = useMemo(() => composition.items.filter((item) => item.isHeader), [composition.items]);
  const body = useMemo(() => composition.items.filter((item) => !item.isHeader), [composition.items]);
  const generatedSlug = () => `episode-${String(episodes.length + 1).padStart(3, "0")}`;

  async function createBlank() {
    const created = await run("エピソード作成", () => api.createEpisode(`第${episodes.length + 1}話`, generatedSlug()));
    await loadEpisodes(); setEpisodeId(created.id); setNotice("エピソードを作成しました");
  }
  async function createRange() {
    if (!rangeStart || !rangeEnd) return;
    const created = await run("範囲からエピソード作成", () => api.createEpisodeRange(`第${episodes.length + 1}話`, generatedSlug(), rangeStart.id, rangeEnd.id));
    await loadEpisodes(); setEpisodeId(created.episode.id); setRangeStart(null); setRangeEnd(null); setNotice(`${created.range.materializedCount}投稿をmaterializeしました`);
  }
  async function updateEntry(entry: EpisodePost, patch: Partial<Pick<EpisodePost, "include" | "isHeader" | "editsJson">>) {
    const next = { ...entry, ...patch };
    setComposition((page) => ({ ...page, items: page.items.map((row) => row.post.id === entry.post.id ? next : row) }));
    await run("投稿設定を保存", () => api.updateEpisodePost(entry.episodeId, entry.post.id, next.include, next.isHeader, next.editsJson));
  }
  async function reorderComposition(next: EpisodePost[]) {
    setComposition((page) => ({ ...page, items: next }));
    if (episodeId) await run("エピソード投稿順を保存", () => api.reorderEpisodePosts(episodeId, next.map((item) => item.post.id)));
  }

  return <section className="page full-height"><header className="page-header"><div><p className="eyebrow">EPISODES</p><h1>エピソード編集</h1></div><div className="actions"><button onClick={createBlank}>新規</button><button disabled={!rangeStart || !rangeEnd} onClick={createRange}>選択範囲から作成</button></div></header>
    <div className="episode-workspace">
      <aside className="panel episode-list"><h2>Episodes</h2><SortableList items={episodes} id={(episode) => episode.id} onReorder={async (rows) => { setEpisodes(rows); await run("エピソード順を保存", () => api.reorderEpisodes(rows.map((row) => row.id))); }} render={(episode) => <button className={episodeId === episode.id ? "list-item selected" : "list-item"} onClick={() => setEpisodeId(episode.id)}><strong>{episode.seq}. {episode.title}</strong><span>{episode.includedCount}/{episode.postCount}</span></button>} />
        {selectedEpisode && <div className="editor-form"><label>Title<input value={title} onChange={(e) => setTitle(e.target.value)} /></label><label>Slug<input value={slug} onChange={(e) => setSlug(e.target.value)} /></label><button onClick={async () => { await run("エピソード更新", () => api.updateEpisode(selectedEpisode.id, title, slug)); await loadEpisodes(); setNotice("保存しました"); }}>保存</button><button className="danger" onClick={async () => { await run("エピソード削除", () => api.deleteEpisode(selectedEpisode.id)); await loadEpisodes(); }}>削除</button></div>}
      </aside>
      <div className="panel source-posts"><h2>Source Posts</h2><select value={threadId ?? ""} onChange={(e) => setThreadId(Number(e.target.value))}>{threads.map((thread) => <option key={thread.id} value={thread.id}>{thread.title}</option>)}</select><input aria-label="source post検索" value={sourceQuery} onChange={(e) => setSourceQuery(e.target.value)} placeholder="検索" /><div className="panel-toolbar"><span>{source.total} posts</span><div><button disabled={sourceOffset === 0} onClick={() => setSourceOffset(Math.max(0, sourceOffset - 100))}>前へ</button><button disabled={sourceOffset + 100 >= source.total} onClick={() => setSourceOffset(sourceOffset + 100)}>次へ</button></div></div>
        <div className="range-buttons"><button disabled={!rangeStart} onClick={() => setRangeStart(null)}>開始 {rangeStart ? `#${rangeStart.number}` : "未選択"}</button><button disabled={!rangeEnd} onClick={() => setRangeEnd(null)}>終了 {rangeEnd ? `#${rangeEnd.number}` : "未選択"}</button></div>
        <PostList posts={source.items} selectedId={rangeEnd?.id ?? rangeStart?.id} onSelect={(post) => !rangeStart ? setRangeStart(post) : setRangeEnd(post)} actionLabel="追加" onAction={async (post) => { if (!episodeId) return; await run("投稿追加", () => api.addEpisodePost(episodeId, post.id)); await loadComposition(); }} />
      </div>
      <div className="panel composition"><h2>Episode Composition</h2>{selectedEpisode ? <>
        <div className="panel-toolbar"><span>{composition.total} posts（{composition.offset + 1}-{Math.min(composition.offset + composition.items.length, composition.total)}）</span><div><button disabled={compositionOffset === 0} onClick={() => setCompositionOffset(Math.max(0, compositionOffset - 200))}>前へ</button><button disabled={compositionOffset + 200 >= composition.total} onClick={() => setCompositionOffset(compositionOffset + 200)}>次へ</button></div></div>
        <div className="bulk-box"><select value={bulkField} onChange={(e) => setBulkField(e.target.value as "uid" | "name")}><option value="uid">UID exact</option><option value="name">Name contains</option></select><input value={bulkValue} onChange={(e) => setBulkValue(e.target.value)} /><select value={bulkScope} onChange={(e) => setBulkScope(e.target.value as "current" | "all")}><option value="current">Current episode</option><option value="all">All episodes</option></select><button onClick={async () => { const result = await run("一括表示", () => api.bulkEpisodePosts(episodeId, bulkField, bulkValue, bulkScope, true)); await loadComposition(); setNotice(`${result.changed}件を表示`); }}>Include</button><button onClick={async () => { const result = await run("一括除外", () => api.bulkEpisodePosts(episodeId, bulkField, bulkValue, bulkScope, false)); await loadComposition(); setNotice(`${result.changed}件を除外`); }}>Exclude</button></div>
        <h3 className="section-label header-label">HEADER <span>{headers.length}</span></h3><CompositionList rows={headers} onChange={updateEntry} onDelete={async (row) => { await api.deleteEpisodePost(row.episodeId, row.post.id); await loadComposition(); }} onReorder={(rows) => reorderComposition([...rows, ...body])} />
        <h3 className="section-label">BODY <span>{body.length}</span></h3><CompositionList rows={body} onChange={updateEntry} onDelete={async (row) => { await api.deleteEpisodePost(row.episodeId, row.post.id); await loadComposition(); }} onReorder={(rows) => reorderComposition([...headers, ...rows])} />
      </> : <p className="empty">エピソードを選択してください</p>}</div>
    </div>
  </section>;
}

function CompositionList({ rows, onChange, onDelete, onReorder }: { rows: EpisodePost[]; onChange: (row: EpisodePost, patch: Partial<Pick<EpisodePost, "include" | "isHeader" | "editsJson">>) => void; onDelete: (row: EpisodePost) => void; onReorder: (rows: EpisodePost[]) => void }) {
  return <div className="composition-list"><SortableList items={rows} id={(row) => row.post.id} onReorder={onReorder} render={(row) => <article className={!row.include ? "composition-row excluded" : row.isHeader ? "composition-row header-post" : "composition-row"}><div><strong>#{row.post.number} {row.post.name}</strong><small>{row.post.uid && `ID:${row.post.uid}`} · {row.origin}</small><details><summary>本文編集</summary><textarea aria-label={`本文編集-${row.post.id}`} defaultValue={editedBody(row)} onBlur={(event) => onChange(row, { editsJson: JSON.stringify({ ...parsedEdits(row.editsJson), body: event.currentTarget.value }) })} /></details></div><label><input aria-label={`include-${row.post.id}`} type="checkbox" checked={row.include} onChange={(e) => onChange(row, { include: e.target.checked })} /> include</label><label><input aria-label={`header-${row.post.id}`} type="checkbox" checked={row.isHeader} onChange={(e) => onChange(row, { isHeader: e.target.checked })} /> header</label><button className="icon danger" aria-label="投稿を削除" onClick={() => onDelete(row)}>×</button></article>} /></div>;
}

function parsedEdits(value: string): Record<string, unknown> {
  try { const parsed: unknown = JSON.parse(value); return parsed && typeof parsed === "object" && !Array.isArray(parsed) ? parsed as Record<string, unknown> : {}; } catch { return {}; }
}

function editedBody(row: EpisodePost): string {
  const body = parsedEdits(row.editsJson).body;
  return typeof body === "string" ? body : row.post.body;
}
