import { useCallback, useEffect, useState } from "react";
import "./App.css";
import { api, toAppError } from "./lib/api";
import type { AppError, PageKey, ProjectInfo } from "./types";
import { ProjectPage } from "./pages/ProjectPage";
import { SourcesPage } from "./pages/SourcesPage";
import { ThreadsPage } from "./pages/ThreadsPage";
import { EpisodesPage } from "./pages/EpisodesPage";
import { PublishPage } from "./pages/PublishPage";
import { ErrorNotice } from "./components/ErrorNotice";

const navigation: Array<{ key: PageKey; label: string }> = [
  { key: "project", label: "Project" },
  { key: "sources", label: "Sources" },
  { key: "threads", label: "Threads" },
  { key: "episodes", label: "Episodes" },
  { key: "publish", label: "Publish" },
];

export default function App() {
  const [page, setPage] = useState<PageKey>("project");
  const [project, setProject] = useState<ProjectInfo | null>(null);
  const [operation, setOperation] = useState("");
  const [notice, setNotice] = useState("");
  const [error, setError] = useState<AppError | null>(null);

  useEffect(() => {
    api.getProjectInfo().then(setProject).catch((reason) => setError(toAppError(reason)));
  }, []);

  const run = useCallback(async <T,>(label: string, task: () => Promise<T>): Promise<T> => {
    setOperation(label);
    setError(null);
    try {
      return await task();
    } catch (reason) {
      const appError = toAppError(reason);
      setError(appError);
      throw appError;
    } finally {
      setOperation("");
    }
  }, []);

  const guardedPage = project ? page : "project";
  const common = { project, run, setNotice, setError };

  return (
    <div className="app-shell">
      <aside className="sidebar">
        <div className="brand"><span>AA</span> MATOME STUDIO</div>
        <nav aria-label="メインナビゲーション">
          {navigation.map((item) => (
            <button
              className={guardedPage === item.key ? "nav-item active" : "nav-item"}
              disabled={!project && item.key !== "project"}
              key={item.key}
              onClick={() => setPage(item.key)}
            >
              {item.label}
            </button>
          ))}
        </nav>
        <div className="project-badge">
          <strong>{project?.name ?? "プロジェクト未選択"}</strong>
          <span title={project?.rootPath}>{project?.rootPath ?? "Project画面から開始してください"}</span>
        </div>
      </aside>
      <main className="workspace">
        {guardedPage === "project" && <ProjectPage {...common} onProject={setProject} />}
        {guardedPage === "sources" && project && <SourcesPage {...common} />}
        {guardedPage === "threads" && project && <ThreadsPage {...common} />}
        {guardedPage === "episodes" && project && <EpisodesPage {...common} />}
        {guardedPage === "publish" && project && <PublishPage {...common} />}
      </main>
      <footer className="status-area" aria-live="polite">
        <span>{operation ? `処理中: ${operation}` : "待機中"}</span>
        {notice && <button className="notice success" onClick={() => setNotice("")}>{notice}</button>}
        {error && <ErrorNotice error={error} onDismiss={() => setError(null)} />}
      </footer>
    </div>
  );
}
