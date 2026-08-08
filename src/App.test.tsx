import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import App from "./App";
import { ErrorNotice } from "./components/ErrorNotice";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn().mockResolvedValue(() => undefined) }));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openPath: vi.fn() }));

const project = { id: 1, name: "Sample", siteTitle: "Sample Site", rootPath: "C:\\sample", createdAt: "now", updatedAt: "now" };

describe("main navigation and errors", () => {
  beforeEach(() => invoke.mockReset());
  it("shows all primary navigation and opens Threads", async () => {
    invoke.mockImplementation((command: string) => {
      if (command === "get_project_info") return Promise.resolve(project);
      if (command === "list_threads") return Promise.resolve([]);
      if (command === "list_posts") return Promise.resolve({ items: [], total: 0, offset: 0, limit: 100 });
      return Promise.resolve([]);
    });
    render(<App />);
    await screen.findByTitle("C:\\sample");
    await userEvent.click(screen.getByRole("button", { name: "Threads" }));
    expect(await screen.findByRole("heading", { name: "スレッドと投稿" })).toBeInTheDocument();
    for (const label of ["Project", "Sources", "Threads", "Episodes", "Publish"]) expect(screen.getByRole("button", { name: label })).toBeInTheDocument();
  });

  it("renders a serializable backend error", () => {
    render(<ErrorNotice error={{ code: "database_error", message: "DBを開けません" }} onDismiss={vi.fn()} />);
    expect(screen.getByText("DBを開けません")).toBeInTheDocument();
    expect(screen.getByText("database_error")).toBeInTheDocument();
  });
});
