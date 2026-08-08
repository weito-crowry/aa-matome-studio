import { DndContext, type DragEndEvent, PointerSensor, useSensor, useSensors } from "@dnd-kit/core";
import { arrayMove, SortableContext, useSortable, verticalListSortingStrategy } from "@dnd-kit/sortable";
import { CSS } from "@dnd-kit/utilities";
import type { ReactNode } from "react";

interface Props<T> { items: T[]; id: (item: T) => number; disabled?: boolean; render: (item: T) => ReactNode; onReorder: (items: T[]) => void }

function SortableRow<T>({ item, itemId, render }: { item: T; itemId: number; render: (item: T) => ReactNode }) {
  const sortable = useSortable({ id: itemId });
  return <div ref={sortable.setNodeRef} style={{ transform: CSS.Transform.toString(sortable.transform), transition: sortable.transition }} className="sortable-row">
    <button className="drag-handle" aria-label="並べ替え" {...sortable.attributes} {...sortable.listeners}>⠿</button>{render(item)}
  </div>;
}

export function SortableList<T>({ items, id, disabled, render, onReorder }: Props<T>) {
  const sensors = useSensors(useSensor(PointerSensor, { activationConstraint: { distance: 5 } }));
  function ended(event: DragEndEvent) {
    if (disabled || !event.over || event.active.id === event.over.id) return;
    const from = items.findIndex((item) => id(item) === event.active.id);
    const to = items.findIndex((item) => id(item) === event.over?.id);
    if (from >= 0 && to >= 0) onReorder(arrayMove(items, from, to));
  }
  return <DndContext sensors={sensors} onDragEnd={ended}><SortableContext items={items.map(id)} strategy={verticalListSortingStrategy}>{items.map((item) => <SortableRow key={id(item)} item={item} itemId={id(item)} render={render} />)}</SortableContext></DndContext>;
}
