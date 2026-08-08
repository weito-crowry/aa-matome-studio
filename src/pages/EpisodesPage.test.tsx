import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { EpisodesPage } from "./EpisodesPage";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

const post = { id: 11, threadId: 2, number: 3, name: "作者", trip: null, email: null, datetimeText: "2020/01/01", uid: "abc", body: "本文", sourcePresent: true };

describe("episode composition", () => {
  beforeEach(() => {
    invoke.mockReset();
    invoke.mockImplementation((command: string) => {
      if (command === "list_episodes") return Promise.resolve([{ id: 4, seq: 1, title: "序章", slug: "prologue", postCount: 1, includedCount: 1 }]);
      if (command === "list_threads") return Promise.resolve([{ id: 2, title: "thread", displayOrder: 1, postCount: 1 }]);
      if (command === "list_posts") return Promise.resolve({ items: [post], total: 1, offset: 0, limit: 100 });
      if (command === "list_episode_posts") return Promise.resolve({ items: [{ episodeId: 4, post, displayOrder: 1, include: true, isHeader: false, origin: "range", editsJson: "{}" }], total: 1, offset: 0, limit: 200 });
      return Promise.resolve(undefined);
    });
  });
  it("persists include and header toggles", async () => {
    render(<EpisodesPage project={null} run={async (_label, task) => task()} setNotice={vi.fn()} setError={vi.fn()} />);
    const include = await screen.findByRole("checkbox", { name: "include-11" });
    const header = screen.getByRole("checkbox", { name: "header-11" });
    await userEvent.click(include);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("update_episode_post", { request: { episodeId: 4, postId: 11, include: false, isHeader: false, editsJson: "{}" } }));
    await userEvent.click(header);
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("update_episode_post", { request: { episodeId: 4, postId: 11, include: false, isHeader: true, editsJson: "{}" } }));
  });
  it("persists body edits", async () => {
    render(<EpisodesPage project={null} run={async (_label, task) => task()} setNotice={vi.fn()} setError={vi.fn()} />);
    const editor = await screen.findByRole("textbox", { name: "本文編集-11" });
    await userEvent.clear(editor);
    await userEvent.type(editor, "編集後");
    await userEvent.tab();
    await waitFor(() => expect(invoke).toHaveBeenCalledWith("update_episode_post", { request: { episodeId: 4, postId: 11, include: true, isHeader: false, editsJson: JSON.stringify({ body: "編集後" }) } }));
  });
});
