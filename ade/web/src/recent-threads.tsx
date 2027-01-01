import { RowLight } from "@rokartur/ui/row-light";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useEffect, useMemo, useLayoutEffect, useRef, useState } from "react";
import type { SessionInfo } from "./bindings";

type Switcher = { order: string[]; selected: string; modifier: string };
export function useRecentThreads(
  sessions: SessionInfo[] | undefined,
  current: string | undefined,
  open: (id: string) => void,
) {
  const history = useRef<string[]>([]);
  const [switcher, setSwitcher] = useState<Switcher | null>(null);
  const titles = useMemo(
    () => new Map(sessions?.filter((s) => !s.side_parent).map((s) => [s.id, s.title])),
    [sessions],
  );
  useLayoutEffect(() => {
    if (!sessions) return;
    const valid = new Set(sessions.filter((s) => !s.side_parent).map((s) => s.id));
    history.current = Array.from(new Set([...(current ? [current] : []), ...history.current, ...valid])).filter((id) =>
      valid.has(id),
    );
    setSwitcher((state) => {
      if (!state) return null;
      const order = state.order.filter((id) => valid.has(id));
      if (order.length < 2 || !valid.has(state.selected)) return null;
      return order.length === state.order.length ? state : { ...state, order };
    });
  }, [sessions, current]);
  useEffect(() => {
    if (!switcher) return;
    const cancel = () => setSwitcher(null);
    const keydown = (event: KeyboardEvent) => {
      if (event.key !== "Escape") return;
      event.preventDefault();
      event.stopImmediatePropagation();
      cancel();
    };
    const keyup = (event: KeyboardEvent) => {
      if (event.key !== switcher.modifier) return;
      cancel();
      if (titles.has(switcher.selected)) open(switcher.selected);
    };
    window.addEventListener("blur", cancel);
    window.addEventListener("keydown", keydown, true);
    window.addEventListener("keyup", keyup, true);
    return () => {
      window.removeEventListener("blur", cancel);
      window.removeEventListener("keydown", keydown, true);
      window.removeEventListener("keyup", keyup, true);
    };
  }, [switcher, open, titles]);
  const step = (by: number, event?: KeyboardEvent) => {
    const order = switcher?.order ?? history.current;
    if (order.length < 2) return;
    const index = order.indexOf(switcher?.selected ?? current ?? "");
    const selected = order[(Math.max(0, index) + by + order.length) % order.length]!;
    const modifier = event?.ctrlKey ? "Control" : event?.metaKey ? "Meta" : event?.altKey ? "Alt" : null;
    if (!modifier) return open(selected);
    setSwitcher({ order, selected, modifier });
  };
  const scroll = useRef<HTMLDivElement>(null);
  const rows = useVirtualizer({
    count: switcher?.order.length ?? 0,
    getScrollElement: () => scroll.current,
    estimateSize: () => 36,
    overscan: 4,
  });
  useLayoutEffect(() => {
    if (switcher) rows.scrollToIndex(switcher.order.indexOf(switcher.selected), { align: "auto" });
  }, [rows, switcher]);
  return {
    step,
    overlay: switcher && (
      <div className="scrim fixed inset-0 z-50 grid place-items-center" onPointerDown={() => setSwitcher(null)}>
        <div
          ref={scroll}
          role="listbox"
          aria-label="Recent sessions"
          className="panel max-h-[60vh] w-80 max-w-full overflow-auto shadow-floating"
        >
          <div className="relative" style={{ height: rows.getTotalSize() }}>
            <RowLight />
            {rows.getVirtualItems().map((row) => {
              const id = switcher.order[row.index]!;
              return (
                <button
                  type="button"
                  key={id}
                  role="option"
                  aria-selected={switcher.selected === id}
                  data-active={switcher.selected === id || undefined}
                  aria-setsize={switcher.order.length}
                  aria-posinset={row.index + 1}
                  style={{ position: "absolute", top: row.start, height: row.size }}
                  className="block w-full truncate rounded-md px-2 text-left text-sm hover:bg-hover"
                  onPointerDown={(e) => e.stopPropagation()}
                  onClick={() => {
                    setSwitcher(null);
                    open(id);
                  }}
                >
                  {titles.get(id) || id}
                </button>
              );
            })}
          </div>
        </div>
      </div>
    ),
  };
}
