import { describe, expect, it } from "vitest";
import { moveEpisode } from "./episodeOrder";

const episode = (id: number) => ({ id, seq: id, title: `Episode ${id}`, slug: `ep-${id}`, postCount: 0, includedCount: 0 });

describe("episode reorder state", () => {
  it("moves an episode without changing stable ids or slugs", () => {
    const result = moveEpisode([episode(1), episode(2), episode(3)], 3, 1);
    expect(result.map((item) => item.id)).toEqual([3, 1, 2]);
    expect(result[0].slug).toBe("ep-3");
  });
});
