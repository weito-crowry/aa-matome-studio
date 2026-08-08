import { useRef } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import type { PostView } from "../types";

interface Props { posts: PostView[]; selectedId?: number | null; onSelect?: (post: PostView) => void; actionLabel?: string; onAction?: (post: PostView) => void }

export function PostList({ posts, selectedId, onSelect, actionLabel, onAction }: Props) {
  const parentRef = useRef<HTMLDivElement>(null);
  const virtualizer = useVirtualizer({ count: posts.length, getScrollElement: () => parentRef.current, estimateSize: () => 170, overscan: 4 });
  return <div className="post-scroll" ref={parentRef}>
    <div className="virtual-list" style={{ height: virtualizer.getTotalSize() }}>
      {virtualizer.getVirtualItems().map((item) => {
        const post = posts[item.index];
        return <article
          className={selectedId === post.id ? "post-card selected" : "post-card"}
          key={post.id}
          ref={virtualizer.measureElement}
          data-index={item.index}
          style={{ transform: `translateY(${item.start}px)` }}
          onClick={() => onSelect?.(post)}
        >
          <header><strong>#{post.number} {post.name ?? "名無しさん"}</strong><span>{post.datetimeText} {post.uid && `ID:${post.uid}`}</span>{onAction && <button onClick={(event) => { event.stopPropagation(); onAction(post); }}>{actionLabel}</button>}</header>
          <pre>{post.body}</pre>
        </article>;
      })}
    </div>
  </div>;
}
