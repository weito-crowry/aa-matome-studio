import { useCallback, useEffect, useState } from "react";
import { api, toAppError } from "../lib/api";
import type { Page, PageProps, PostView, ThreadSummary } from "../types";
import { PostList } from "../components/PostList";
import { SortableList } from "../components/SortableList";

const emptyPage: Page<PostView> = { items: [], total: 0, offset: 0, limit: 100 };

export function ThreadsPage({ run, setNotice, setError }: PageProps) {
  const [filter, setFilter] = useState("");
  const [threads, setThreads] = useState<ThreadSummary[]>([]);
  const [threadId, setThreadId] = useState<number | null>(null);
  const [query, setQuery] = useState("");
  const [page, setPage] = useState(emptyPage);
  const loadThreads = useCallback(async () => { try { const rows = await api.listThreads(filter); setThreads(rows); setThreadId((current) => current && rows.some((row) => row.id === current) ? current : rows[0]?.id ?? null); } catch (reason) { setError(toAppError(reason)); } }, [filter, setError]);
  const loadPosts = useCallback(async (offset = 0) => { if (threadId === null) { setPage(emptyPage); return; } try { setPage(await api.listPosts(threadId, query, offset, 100)); } catch (reason) { setError(toAppError(reason)); } }, [threadId, query, setError]);
  useEffect(() => { void loadThreads(); }, [loadThreads]);
  useEffect(() => { void loadPosts(); }, [loadPosts]);

  async function reordered(next: ThreadSummary[]) {
    setThreads(next);
    await run("スレッド順を保存", () => api.reorderThreads(next.map((thread) => thread.id), filter));
    setNotice("スレッド順を保存しました");
  }

  return <section className="page full-height"><header className="page-header"><div><p className="eyebrow">THREADS</p><h1>スレッドと投稿</h1></div><label className="search">投稿検索<input value={query} onChange={(event) => setQuery(event.target.value)} placeholder="本文・名前・ID・番号" /></label></header>
    <div className="split-workspace">
      <aside className="panel thread-panel"><label>タイトルfilter<input value={filter} onChange={(event) => setFilter(event.target.value)} /></label>{filter && <p className="hint">filter中は並べ替えできません</p>}
        <SortableList items={threads} id={(thread) => thread.id} disabled={Boolean(filter)} onReorder={(items) => void reordered(items)} render={(thread) => <button className={threadId === thread.id ? "list-item selected" : "list-item"} onClick={() => setThreadId(thread.id)}><strong>{thread.title}</strong><span>{thread.postCount} posts</span></button>} />
      </aside>
      <div className="panel post-panel"><div className="panel-toolbar"><span>{page.total} posts</span><div><button disabled={page.offset === 0} onClick={() => loadPosts(Math.max(0, page.offset - page.limit))}>前へ</button><button disabled={page.offset + page.limit >= page.total} onClick={() => loadPosts(page.offset + page.limit)}>次へ</button></div></div><PostList posts={page.items} /></div>
    </div>
  </section>;
}
