import { useState } from "react";
import { openPath } from "@tauri-apps/plugin-opener";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../lib/api";
import type { BuildResult, PageProps } from "../types";

export function PublishPage({ project, run, setNotice }: PageProps) {
  const [result, setResult] = useState<BuildResult | null>(null);
  const runBuild = async (preview: boolean) => {
    const built = await run(preview ? "Preview build" : "Static site build", preview ? api.previewSite : api.buildSite);
    setResult(built); setNotice(`${built.episodeCount} episodes / ${built.postCount} posts を生成しました`);
    if (preview) await openPath(`${built.outputPath}\\index.html`);
  };
  return <section className="page"><header className="page-header"><div><p className="eyebrow">PUBLISH</p><h1>サイト生成</h1></div></header>
    <article className="publish-hero"><div><span className="pill success">LOCAL STATIC SITE</span><h2>{project?.siteTitle}</h2><p>includeされた投稿を、HEADER優先・episode順で安全にHTMLへ書き出します。既存siteは完成後に切り替えます。</p><div className="actions"><button onClick={() => runBuild(true)}>Preview</button><button className="primary" onClick={() => runBuild(false)}>Build</button><button disabled={!project} onClick={() => project && openPath(`${project.rootPath}\\site\\index.html`)}>Open Site</button></div></div>
      <div className="build-summary">{result ? <><strong>{result.episodeCount}</strong><span>episodes</span><strong>{result.postCount}</strong><span>posts</span><small>{result.outputPath}</small></> : <p>まだこのセッションでbuildしていません。</p>}</div>
    </article>
    <article className="card"><h2>Build rules</h2><ul><li>本文はHTML escapeし、同一episode内の参照だけをlink化</li><li>AAは改行・NBSP・zero-width文字を正規化し、折返しなしのpre表示</li><li>失敗時は現在のsiteを保持し、build履歴へ記録</li></ul><div className="actions"><button onClick={async () => { const exported = await run("JSON export", api.exportEpisodesJson); setNotice(`${exported.episodes} episodes / ${exported.posts} posts をJSONへ出力しました`); }}>Export JSON</button><button onClick={async () => { const path = await open({ multiple: false, filters: [{ name: "JSON", extensions: ["json"] }] }); if (!path) return; const imported = await run("JSON import", () => api.importEpisodesJson(path)); setNotice(`${imported.episodes} episodes / ${imported.posts} posts をSQLiteへ取り込みました${imported.warnings.length ? `（警告${imported.warnings.length}件）` : ""}`); }}>Import JSON</button></div></article>
  </section>;
}
