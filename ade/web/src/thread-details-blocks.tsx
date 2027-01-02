// The blocks of the thread details card in the saved order. Neighbors of one group share a section; each block moves by
// the grip in its left gutter, dragged or with the arrow keys. Ported from T3 Code (ThreadDetailsBlocks.tsx at
// 146d4b69), with the browser's own drag. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { useTranslation } from "./internationalization";
import { Glyph } from "./thread-details-section";
import { items as labels, moveItem, type Item } from "./thread-details-prefs";

type Group = "workspace" | "versionControl" | "relationships";
const GROUP: Partial<Record<Item, Group>> = {
  environment: "workspace",
  workspace: "workspace",
  openIn: "workspace",
  scripts: "workspace",
  branch: "versionControl",
  gitActions: "versionControl",
  repositories: "versionControl",
  changes: "versionControl",
  lineage: "relationships",
  sideChats: "relationships",
};

/** Runs of neighbors that share a section. */
export function runsOf(shown: readonly Item[]) {
  const runs: { group?: Group; items: Item[] }[] = [];
  for (const item of shown) {
    const group = GROUP[item];
    const last = runs.at(-1);
    if (last && group && last.group === group) last.items.push(item);
    else runs.push({ group, items: [item] });
  }
  return runs;
}

export function DetailsBlocks({
  order,
  shown,
  render,
  reorder,
}: {
  order: Item[];
  shown: Item[];
  render: (item: Item) => ReactNode;
  reorder: (next: Item[]) => void;
}) {
  const t = useTranslation();
  const list = useRef<HTMLDivElement>(null);
  const [dragged, setDragged] = useState<Item | null>(null);
  const [over, setOver] = useState<Item | null>(null);
  const moved = useRef<Item | null>(null);
  const sequence = order.join();
  // A block that lands in another section gets a new grip there: the focus follows once the new order is drawn.
  useLayoutEffect(() => {
    if (!moved.current) return;
    list.current?.querySelector<HTMLElement>(`[data-details-item="${moved.current}"] > .thread-details-grip`)?.focus();
    moved.current = null;
  }, [sequence]);
  const end = () => {
    setDragged(null);
    setOver(null);
  };
  /** Moves past the next block that shows something. */
  const step = (item: Item, by: -1 | 1) => {
    const blocks = [...(list.current?.querySelectorAll<HTMLElement>("[data-details-item]") ?? [])]
      .filter((block) => block.getClientRects().length > 0)
      .map((block) => block.dataset.detailsItem as Item);
    const next = blocks[blocks.indexOf(item) + by];
    if (!next) return;
    moved.current = item;
    reorder(moveItem(order, item, next));
  };
  const runs = runsOf(shown);
  return (
    <div ref={list} className="thread-details-units">
      {runs.map((run, index) => {
        const name = run.group ?? run.items[0]!;
        const nth = runs.slice(0, index).filter((other) => run.group && other.group === run.group).length;
        return (
          <div key={`${name}-${nth}`} className="thread-details-unit">
            <div className={run.group && "thread-details-group"}>
              {run.items.map((item) => (
                <div
                  key={item}
                  data-details-item={item}
                  data-single={!run.group}
                  data-dragging={dragged === item || undefined}
                  data-drop={
                    dragged && over === item && dragged !== item
                      ? order.indexOf(dragged) < order.indexOf(item)
                        ? "after"
                        : "before"
                      : undefined
                  }
                  className="thread-details-item"
                  onDragOver={(event) => {
                    if (!dragged) return;
                    event.preventDefault();
                    if (over !== item) setOver(item);
                  }}
                  onDrop={(event) => {
                    if (!dragged) return;
                    event.preventDefault();
                    if (dragged !== item) reorder(moveItem(order, dragged, item));
                    end();
                  }}
                >
                  <button
                    type="button"
                    draggable
                    className="thread-details-grip"
                    aria-label={t("Move {item} in the card", { item: t(labels[item]) })}
                    onDragStart={(event) => {
                      setDragged(item);
                      event.dataTransfer.effectAllowed = "move";
                      event.dataTransfer.setData("text/plain", labels[item]);
                    }}
                    onDragEnd={end}
                    onKeyDown={(event) => {
                      if (event.key !== "ArrowUp" && event.key !== "ArrowDown") return;
                      event.preventDefault();
                      event.stopPropagation();
                      step(item, event.key === "ArrowUp" ? -1 : 1);
                    }}
                  >
                    <Glyph name="grip-vertical" className="size-3" />
                  </button>
                  <div data-details-block>{render(item)}</div>
                </div>
              ))}
            </div>
          </div>
        );
      })}
    </div>
  );
}
