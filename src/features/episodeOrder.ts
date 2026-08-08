import type { EpisodeSummary } from "../types";

export function moveEpisode(items: EpisodeSummary[], activeId: number, overId: number): EpisodeSummary[] {
  const from = items.findIndex((item) => item.id === activeId);
  const to = items.findIndex((item) => item.id === overId);
  if (from < 0 || to < 0 || from === to) return items;
  const next = [...items];
  const [moved] = next.splice(from, 1);
  next.splice(to, 0, moved);
  return next;
}
