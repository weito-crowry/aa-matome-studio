import { useState } from "react";
import { open } from "@tauri-apps/plugin-dialog";
import { api } from "../lib/api";
import type { ImportReport, LegacyScan, PageProps, ProjectInfo } from "../types";

interface Props extends Pick<PageProps, "run" | "setNotice"> { onProject: (project: ProjectInfo) => void }

export function LegacyImport({ run, setNotice, onProject }: Props) {
  const [scan, setScan] = useState<LegacyScan | null>(null);
  const [target, setTarget] = useState("");
  const [name, setName] = useState("");
  const [selected, setSelected] = useState<string | null>(null);
  const [report, setReport] = useState<ImportReport | null>(null);
  async function pickLegacy() { const path = await open({ directory: true, multiple: false }); if (path) { setScan(await run("Legacy project調査", () => api.scanLegacy(path))); setSelected(null); } }
  async function pickTarget() { const path = await open({ directory: true, multiple: false }); if (path) setTarget(path); }
  async function importProject() {
    if (!scan || !target || !name) return;
    const result = await run("Legacy project import", () => api.importLegacy(scan.legacyRoot, target, name, selected));
    setReport(result); const project = await api.openProject(target); onProject(project); setNotice("Legacy importが完了しました");
  }
  return <article className="card legacy-import"><h2>Legacy Import</h2><p>旧projectを読み取り、新しいprojectへ移行します。JSON編集状態は候補から明示的に選択してください。</p><div className="actions"><button onClick={pickLegacy}>旧projectを選択</button><button onClick={pickTarget}>新project作成先を選択</button></div>
    {scan && <div className="scan-result"><strong>{scan.legacyRoot}</strong><p>DB: {scan.databasePath ? "検出" : "なし"} / Raw: {scan.counts.rawFiles} files</p><fieldset><legend>Episode post編集状態</legend><label><input type="radio" checked={selected === null} onChange={() => setSelected(null)} /> JSONを使用せずDB rangeから生成</label>{scan.jsonCandidates.map((candidate) => <label key={candidate.path}><input type="radio" disabled={!candidate.valid} checked={selected === candidate.path} onChange={() => setSelected(candidate.path)} /> {candidate.directory}/{candidate.format}: {candidate.episodeCount} episodes / {candidate.postCount} items <small>{candidate.relativePath}{candidate.warning && ` — ${candidate.warning}`}</small></label>)}</fieldset><label>新project名<input value={name} onChange={(e) => setName(e.target.value)} /></label><p className="path">作成先: {target || "未選択"}</p><button className="primary" disabled={!target || !name} onClick={importProject}>Import</button></div>}
    {report && <div className="report-grid">{Object.entries(report.counts).map(([key, value]) => <div key={key}><strong>{String(value)}</strong><span>{key}</span></div>)}</div>}
  </article>;
}
