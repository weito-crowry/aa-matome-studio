import { useCallback, useEffect, useState } from "react";
import { listen } from "@tauri-apps/api/event";
import { api, toAppError } from "../lib/api";
import type { LinkPreview, PageProps, SourceConfig, SourceDocument } from "../types";

const initial: SourceConfig = { url: "", sameDomain: true, includeUrlPattern: "", excludeUrlPattern: "", includeTextPattern: "", excludeTextPattern: "", ignoreCaseText: true, maxLinks: null, delayMs: 500 };

export function SourcesPage({ run, setNotice, setError }: PageProps) {
  const [config, setConfig] = useState(initial);
  const [preview, setPreview] = useState<LinkPreview[]>([]);
  const [documents, setDocuments] = useState<SourceDocument[]>([]);
  const [progress, setProgress] = useState("");
  const update = <K extends keyof SourceConfig>(key: K, value: SourceConfig[K]) => setConfig((current) => ({ ...current, [key]: value }));
  const refresh = useCallback(() => api.listSourceDocuments().then(setDocuments).catch((reason) => setError(toAppError(reason))), [setError]);
  useEffect(() => { refresh(); const unlisten = listen<{ current: number; total: number | null; url: string | null }>("download-progress", ({ payload }) => setProgress(`${payload.current}/${payload.total ?? "?"} ${payload.url ?? ""}`)); return () => { void unlisten.then((fn) => fn()); }; }, [refresh]);

  return <section className="page">
    <header className="page-header"><div><p className="eyebrow">SOURCES</p><h1>取得と取り込み</h1></div><span>{progress}</span></header>
    <div className="source-layout">
      <form className="card form-stack" onSubmit={(event) => event.preventDefault()}>
        <label>Index URL<input type="url" value={config.url} onChange={(e) => update("url", e.target.value)} placeholder="https://..." /></label>
        <div className="two-columns"><label>URL include<input value={config.includeUrlPattern} onChange={(e) => update("includeUrlPattern", e.target.value)} /></label><label>URL exclude<input value={config.excludeUrlPattern} onChange={(e) => update("excludeUrlPattern", e.target.value)} /></label></div>
        <div className="two-columns"><label>Anchor include<input value={config.includeTextPattern} onChange={(e) => update("includeTextPattern", e.target.value)} /></label><label>Anchor exclude<input value={config.excludeTextPattern} onChange={(e) => update("excludeTextPattern", e.target.value)} /></label></div>
        <div className="inline-fields"><label><input type="checkbox" checked={config.sameDomain} onChange={(e) => update("sameDomain", e.target.checked)} /> same-domain</label><label><input type="checkbox" checked={config.ignoreCaseText} onChange={(e) => update("ignoreCaseText", e.target.checked)} /> text大小無視</label><label>最大<input type="number" min="1" value={config.maxLinks ?? ""} onChange={(e) => update("maxLinks", e.target.value ? Number(e.target.value) : null)} /></label><label>delay ms<input type="number" min="0" value={config.delayMs} onChange={(e) => update("delayMs", Number(e.target.value))} /></label></div>
        <div className="actions"><button disabled={!config.url} onClick={async () => setPreview(await run("リンクpreview", () => api.previewSourceLinks(config)))}>Preview</button><button disabled={!config.url} onClick={async () => { const report = await run("ダウンロード", () => api.downloadSources(config)); await refresh(); setNotice(`${report.fetchedHtml}件取得、${report.failedOrSkipped}件失敗/skip`); }}>Download</button><button onClick={async () => { const report = await run("取り込み", api.ingestSources); setNotice(`${report.posts}投稿を取り込みました`); }}>Ingest</button><button className="primary" disabled={!config.url} onClick={async () => { const report = await run("取得と取り込み", () => api.downloadAndIngest(config)); await refresh(); setNotice(`${report.fetchedHtml}文書・${report.ingests.reduce((sum, item) => sum + item.posts, 0)}投稿`); }}>Download + Ingest</button></div>
      </form>
      {preview.length > 0 && <article className="card scroll-card"><h2>リンク preview <small>{preview.length}</small></h2>{preview.map((link) => <div className="source-row" key={link.url}><strong>{link.anchorText || "(no text)"}</strong><span>{link.url}</span></div>)}</article>}
    </div>
    <article className="card table-card"><h2>Source documents <small>{documents.length}</small></h2><table><thead><tr><th>Status</th><th>リンク</th><th>取得日時</th><th>エラー</th></tr></thead><tbody>{documents.map((doc) => <tr key={doc.id}><td><span className={doc.errorText ? "pill error" : "pill success"}>{doc.httpStatus ?? "—"}</span></td><td><strong>{doc.anchorText}</strong><small>{doc.url}</small></td><td>{doc.fetchedAt ?? "未取得"}</td><td>{doc.errorText}</td></tr>)}</tbody></table></article>
  </section>;
}
