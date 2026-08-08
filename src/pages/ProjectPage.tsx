import { useEffect, useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../lib/api";
import type { PageProps, ProjectInfo } from "../types";
import { LegacyImport } from "../components/LegacyImport";

const RECENTS_KEY = "aa-matome-studio.recent-projects";

interface Props extends PageProps { onProject: (project: ProjectInfo | null) => void }

export function ProjectPage({ project, run, setNotice, onProject }: Props) {
  const [name, setName] = useState("");
  const [siteTitle, setSiteTitle] = useState(project?.siteTitle ?? "");
  const [recents, setRecents] = useState<string[]>(() => {
    try { return JSON.parse(localStorage.getItem(RECENTS_KEY) ?? "[]") as string[]; } catch { return []; }
  });
  useEffect(() => { setSiteTitle(project?.siteTitle ?? ""); }, [project?.siteTitle]);

  const remember = (root: string) => {
    const current = (() => {
      try { return JSON.parse(localStorage.getItem(RECENTS_KEY) ?? "[]") as string[]; } catch { return []; }
    })();
    const next = [root, ...current.filter((item) => item !== root)].slice(0, 8);
    localStorage.setItem(RECENTS_KEY, JSON.stringify(next));
    setRecents(next);
  };
  const chooseFolder = () => open({ directory: true, multiple: false });

  async function create() {
    const root = await chooseFolder();
    if (!root) return;
    const info = await run("プロジェクト作成", () => api.createProject(root, name));
    remember(info.rootPath); onProject(info); setSiteTitle(info.siteTitle); setNotice("プロジェクトを作成しました");
  }
  async function openPath(root?: string) {
    const chosen = root ?? await chooseFolder();
    if (!chosen) return;
    const info = await run("プロジェクトを開く", () => api.openProject(chosen));
    remember(info.rootPath); onProject(info); setSiteTitle(info.siteTitle); setNotice("プロジェクトを開きました");
  }

  return <section className="page">
    <header className="page-header"><div><p className="eyebrow">PROJECT</p><h1>プロジェクト</h1></div></header>
    {project ? <div className="card-grid">
      <article className="card"><h2>{project.name}</h2><p className="path">{project.rootPath}</p>
        <label>サイトタイトル<input value={siteTitle} onChange={(event) => setSiteTitle(event.target.value)} /></label>
        <div className="actions"><button onClick={async () => { const info = await run("タイトル保存", () => api.updateSiteTitle(siteTitle)); onProject(info); setNotice("保存しました"); }}>保存</button>
          <button className="danger" onClick={async () => { await run("プロジェクトを閉じる", api.closeProject); onProject(null); setNotice("閉じました"); }}>閉じる</button></div>
      </article>
      <article className="card"><h2>別のプロジェクト</h2><button onClick={() => openPath()}>フォルダーから開く</button></article>
    </div> : <div className="card-grid">
      <article className="card"><h2>新規作成</h2><label>プロジェクト名<input value={name} onChange={(event) => setName(event.target.value)} placeholder="まとめ名" /></label><button disabled={!name.trim()} onClick={create}>作成先を選択</button></article>
      <article className="card"><h2>既存プロジェクト</h2><button onClick={() => openPath()}>フォルダーから開く</button>
        {recents.length > 0 && <div className="recent-list"><h3>最近利用したプロジェクト</h3>{recents.map((root) => <button className="link-button" key={root} onClick={() => openPath(root)}>{root}</button>)}</div>}
      </article>
    </div>}
    <LegacyImport run={run} setNotice={setNotice} onProject={(info) => { remember(info.rootPath); onProject(info); setSiteTitle(info.siteTitle); }} />
  </section>;
}
