import { render, screen, waitFor } from "@testing-library/react";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { ThreadsPage } from "./ThreadsPage";

const invoke = vi.fn();
vi.mock("@tauri-apps/api/core", () => ({ invoke: (...args: unknown[]) => invoke(...args) }));

describe("thread list", () => {
  beforeEach(() => invoke.mockReset());
  it("loads thread summaries without loading every post", async () => {
    invoke.mockImplementation((command: string) => command === "list_threads"
      ? Promise.resolve([{ id: 7, title: "第一スレ", displayOrder: 1, postCount: 24000 }])
      : Promise.resolve({ items: [], total: 24000, offset: 0, limit: 100 }));
    render(<ThreadsPage project={null} run={async (_label, task) => task()} setNotice={vi.fn()} setError={vi.fn()} />);
    expect(await screen.findByText("第一スレ")).toBeInTheDocument();
    await waitFor(() => expect(screen.getAllByText("24000 posts")).toHaveLength(2));
    expect(invoke).toHaveBeenCalledWith("list_posts", expect.objectContaining({ request: expect.objectContaining({ limit: 100 }) }));
  });
});
