// The map of linked environments (HOST-10): this computer in the middle, every computer it links to or that links to
// it around it, a line from the computer that works to the one it works on, as thick as the access it has there.
// Zoom with the buttons, +, - and 0, or Ctrl/⌘ and the wheel; drag the empty map to pan; Shift-drag or Shift-click to
// select several; arrow keys move between computers; drag the plus of this computer onto another to link it. What the
// other computers sent is drawn as text. `linked-hosts-map.test.tsx` reads it; the layout is `mapOf` in the model.
import { Button } from "@rokartur/ui/button";
import {
  EmptyStateActions,
  EmptyStateBody,
  EmptyStateDescription,
  EmptyStateRoot,
  EmptyStateTitle,
} from "@rokartur/ui/empty-state";
import { SearchField } from "@rokartur/ui/search-field";
import {
  useEffect,
  useId,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import { EnvironmentIcon } from "./environment-icons";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import type { LinkedHostsView } from "./linked-hosts-ipc";
import {
  LOCAL_NODE,
  accessTitle,
  boundsOf,
  fit,
  inRectangle,
  mapMatches,
  mapOf,
  nextNode,
  zoom,
  type MapEdge,
  type MapNode,
  type Tone,
  type View,
} from "./linked-hosts-model";

/** The canvas before it is measured, and in a test. */
const DEFAULT_SIZE = { width: 640, height: 360 };
/** How near a drop must land to a computer to mean it, in pixels. */
const DROP_RADIUS = 32;
/** A pointer that moved less than this between down and up clicked. */
const CLICK_SLOP = 4;

const TONE_COLOR: Record<Tone, string> = {
  success: "var(--color-success)",
  warning: "var(--color-warning)",
  danger: "var(--color-danger)",
  neutral: "var(--color-border-strong)",
};

type Drag =
  | { kind: "pan"; from: [number, number]; view: View; moved: boolean }
  | { kind: "box"; from: [number, number]; to: [number, number] }
  | { kind: "link"; at: [number, number]; moved: boolean };

export function LinkedMap({
  view,
  locked,
  selected,
  focus,
  onFocus,
  onSelect,
  onLink,
  onLinkSeveral,
  details,
}: {
  view: LinkedHostsView;
  /** Linking is not offered: linked environments are off or managed. */
  locked: boolean;
  /** The computers ticked for "Link several…". */
  selected: ReadonlySet<string>;
  /** The computer whose details show under the map. */
  focus: string | null;
  onFocus: (id: string | null) => void;
  onSelect: (ids: string[]) => void;
  /** Link this computer to `target`, or to a computer not on the map. */
  onLink: (target: MapNode | null) => void;
  onLinkSeveral: (ids: string[]) => void;
  /** What shows under the map for the computer in focus. */
  details?: ReactNode;
}) {
  const t = useTranslation();
  const layout = useMemo(() => mapOf(view), [view]);
  const [size, setSize] = useState(DEFAULT_SIZE);
  const [manual, setManual] = useState<View | null>(null);
  const [query, setQuery] = useState("");
  const [drag, setDrag] = useState<Drag | null>(null);
  const canvas = useRef<HTMLDivElement | null>(null);
  const keys = useId();
  const fitted = fit(boundsOf(layout.nodes), size.width, size.height);
  const shown = manual ?? fitted;
  const matches = query.trim() ? mapMatches(layout.nodes, query) : null;

  // The canvas's own size, as the settings page gives it.
  useEffect(() => {
    const element = canvas.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(([entry]) => {
      if (!entry) return;
      const { width, height } = entry.contentRect;
      if (width > 0 && height > 0) setSize({ width, height });
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // A pinch, or Ctrl/⌘ and the wheel, zooms where the pointer is; plain scrolling stays the page's. React's wheel
  // listener cannot stop the page zooming, so this one is the element's own.
  const latest = useRef(shown);
  latest.current = shown;
  useEffect(() => {
    const element = canvas.current;
    if (!element) return;
    const wheel = (event: WheelEvent) => {
      if (!event.ctrlKey && !event.metaKey) return;
      event.preventDefault();
      const box = element.getBoundingClientRect();
      setManual(zoom(latest.current, Math.exp(-event.deltaY / 300), event.clientX - box.left, event.clientY - box.top));
    };
    element.addEventListener("wheel", wheel, { passive: false });
    return () => element.removeEventListener("wheel", wheel);
  }, []);

  const screen = (node: Pick<MapNode, "x" | "y">): [number, number] => [
    node.x * shown.scale + shown.x,
    node.y * shown.scale + shown.y,
  ];
  const pointer = (event: PointerEvent<HTMLElement>): [number, number] => {
    const box = canvas.current?.getBoundingClientRect();
    return [event.clientX - (box?.left ?? 0), event.clientY - (box?.top ?? 0)];
  };
  const zoomBy = (factor: number) => setManual(zoom(shown, factor, size.width / 2, size.height / 2));
  const centre = (id: string) => {
    const node = layout.nodes.find((each) => each.id === id);
    if (!node) return;
    setManual({
      scale: shown.scale,
      x: size.width / 2 - node.x * shown.scale,
      y: size.height / 2 - node.y * shown.scale,
    });
  };
  const focusNode = (id: string) => {
    canvas.current?.querySelector<HTMLElement>(`[data-node="${CSS.escape(id)}"]`)?.focus({ preventScroll: true });
  };
  const nodeAt = (at: [number, number]) =>
    layout.nodes.find((node) => {
      const [x, y] = screen(node);
      return Math.hypot(x - at[0], y - at[1]) <= DROP_RADIUS;
    }) ?? null;
  const tick = (id: string) => {
    const next = new Set(selected);
    if (next.has(id)) next.delete(id);
    else next.add(id);
    next.delete(LOCAL_NODE);
    onSelect([...next]);
  };

  const onPointerDown = (event: PointerEvent<HTMLDivElement>) => {
    if (event.button !== 0 || drag) return;
    if ((event.target as Element).closest("button")) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    const at = pointer(event);
    setDrag(event.shiftKey ? { kind: "box", from: at, to: at } : { kind: "pan", from: at, view: shown, moved: false });
  };
  const onPointerMove = (event: PointerEvent<HTMLDivElement>) => {
    if (!drag) return;
    const at = pointer(event);
    if (drag.kind === "box") setDrag({ ...drag, to: at });
    else if (drag.kind === "link") setDrag({ kind: "link", at, moved: true });
    else {
      const [dx, dy] = [at[0] - drag.from[0], at[1] - drag.from[1]];
      if (!drag.moved && Math.hypot(dx, dy) < CLICK_SLOP) return;
      setDrag({ ...drag, moved: true });
      setManual({ ...drag.view, x: drag.view.x + dx, y: drag.view.y + dy });
    }
  };
  const onPointerUp = (event: PointerEvent<HTMLDivElement>, cancelled: boolean) => {
    if (!drag) return;
    setDrag(null);
    if (cancelled) return;
    if (drag.kind === "box") {
      const inside = inRectangle(layout.nodes, shown, drag.from, drag.to).filter((id) => id !== LOCAL_NODE);
      onSelect([...new Set([...selected, ...inside])]);
    } else if (drag.kind === "pan" && !drag.moved) {
      onFocus(null);
    } else if (drag.kind === "link") {
      const target = drag.moved ? nodeAt(pointer(event)) : null;
      onLink(target && target.id !== LOCAL_NODE ? target : null);
    }
  };
  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const current = (event.target as Element).closest<HTMLElement>("[data-node]")?.dataset.node ?? null;
    if (event.key.startsWith("Arrow")) {
      const next = nextNode(layout.nodes, current, event.key as "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight");
      if (next) {
        event.preventDefault();
        focusNode(next);
      }
    } else if (event.key === "+" || event.key === "=") zoomBy(1.25);
    else if (event.key === "-") zoomBy(0.8);
    else if (event.key === "0") setManual(null);
    else if (event.key === " " && current && current !== LOCAL_NODE) {
      event.preventDefault();
      tick(current);
    } else if (event.key === "Escape" && selected.size) {
      event.preventDefault();
      onSelect([]);
    }
  };

  if (layout.nodes.length === 1) {
    return (
      <EmptyStateRoot aria-label="Map of linked environments">
        <EmptyStateBody>
          <EmptyStateTitle>No linked environments</EmptyStateTitle>
          <EmptyStateDescription>
            Link a computer running Agent, or invite one to link to this computer, and it appears here.
          </EmptyStateDescription>
        </EmptyStateBody>
        {!locked && (
          <EmptyStateActions>
            <Button size="sm" variant="primary" onClick={() => onLink(null)}>
              Link a computer
            </Button>
          </EmptyStateActions>
        )}
      </EmptyStateRoot>
    );
  }

  const local = layout.nodes[0] as MapNode;
  const [localX, localY] = screen(local);
  const box =
    drag?.kind === "box"
      ? {
          left: Math.min(drag.from[0], drag.to[0]),
          top: Math.min(drag.from[1], drag.to[1]),
          width: Math.abs(drag.to[0] - drag.from[0]),
          height: Math.abs(drag.to[1] - drag.from[1]),
        }
      : null;
  const over = drag?.kind === "link" && drag.moved ? nodeAt(drag.at) : null;
  return (
    <div className="grid overflow-hidden rounded-panel border border-border bg-surface">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 border-b border-border px-3 py-1.5">
        <div className="w-48">
          <SearchField
            label="Find a computer on the map"
            hideLabel
            placeholder="Find a computer"
            value={query}
            onValueChange={setQuery}
            onKeyDown={(event) => {
              if (event.key !== "Enter" || !matches) return;
              const first = layout.nodes.find((node) => matches.has(node.id));
              if (!first) return;
              event.preventDefault();
              centre(first.id);
              focusNode(first.id);
            }}
          />
        </div>
        <p role="status" className="min-w-0 text-xs text-secondary">
          {matches === null
            ? ""
            : matches.size === 0
              ? "No computer by that name"
              : `${matches.size} ${matches.size === 1 ? "match" : "matches"}`}
        </p>
        <div className="ml-auto flex items-center gap-2">
          {selected.size > 0 && (
            <span className="flex items-center gap-1 text-xs">
              <span role="status">{t("{n} selected", { n: selected.size })}</span>
              <Button size="sm" variant="ghost" onClick={() => onSelect([])}>
                {t("Clear")}
              </Button>
            </span>
          )}
          {!locked && (
            <Button
              size="sm"
              variant="secondary"
              title="Shift-click or Shift-drag to select several"
              onClick={() => onLinkSeveral([...selected])}
            >
              Link several…
            </Button>
          )}
        </div>
      </div>
      <div
        ref={canvas}
        role="group"
        aria-label="Map of linked environments"
        aria-describedby={keys}
        data-dragging={drag ? "" : undefined}
        className="relative h-80 cursor-grab touch-none overflow-hidden select-none data-dragging:cursor-grabbing"
        style={{
          backgroundImage: "radial-gradient(circle, var(--color-border) 1px, transparent 1.5px)",
          backgroundSize: `${24 * shown.scale}px ${24 * shown.scale}px`,
          backgroundPosition: `${shown.x}px ${shown.y}px`,
        }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={(event) => onPointerUp(event, false)}
        onPointerCancel={(event) => onPointerUp(event, true)}
        onKeyDown={onKeyDown}
      >
        <svg aria-hidden className="pointer-events-none absolute inset-0 size-full">
          {layout.edges.map((edge) => (
            <Edge key={edge.id} edge={edge} layout={layout.nodes} screen={screen} dimmed={dimmed(edge, matches)} />
          ))}
          {drag?.kind === "link" && drag.moved && (
            <line
              x1={localX}
              y1={localY}
              x2={over ? screen(over)[0] : drag.at[0]}
              y2={over ? screen(over)[1] : drag.at[1]}
              stroke="var(--color-accent)"
              strokeWidth={2}
              strokeDasharray="6 4"
            />
          )}
        </svg>
        {layout.nodes.map((node) => {
          const [x, y] = screen(node);
          return (
            <Node
              key={node.id}
              node={node}
              x={x}
              y={y}
              dimmed={matches !== null && !matches.has(node.id)}
              ticked={selected.has(node.id)}
              focused={focus === node.id}
              target={over?.id === node.id}
              onClick={(shift) => (shift && node.id !== LOCAL_NODE ? tick(node.id) : onFocus(node.id))}
            />
          );
        })}
        {!locked && (
          <button
            type="button"
            aria-label="Link a computer to this one"
            title="Drag onto a computer to link it, or click to link one not on the map"
            className="absolute flex size-6 -translate-1/2 cursor-crosshair items-center justify-center rounded-full border border-border-strong bg-surface-raised text-secondary shadow-resting press hover:border-accent-ink hover:text-accent-ink"
            style={{ left: localX + 30, top: localY + 22 }}
            onPointerDown={(event) => {
              if (event.button !== 0) return;
              event.stopPropagation();
              canvas.current?.setPointerCapture(event.pointerId);
              setDrag({ kind: "link", at: pointer(event), moved: false });
            }}
            onClick={(event) => {
              // A drag ends here too: only a click made with the keyboard, or one that did not move, links by itself.
              if (event.detail === 0) onLink(null);
            }}
          >
            <Icon name="plus" className="size-3" />
          </button>
        )}
        {box && (
          <div
            aria-hidden
            style={box}
            className="pointer-events-none absolute rounded-sm border border-accent bg-accent/10"
          />
        )}
        <p id={keys} className="sr-only">
          Arrow keys move between computers. Enter shows a computer's details. Space selects it for linking several at
          once. Plus and minus zoom, zero fits the map.
        </p>
      </div>
      <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border px-3 py-1">
        <p className="min-w-64 flex-1 text-xs text-secondary">
          A line goes from the computer that works to the one it works on, thicker for more access; dashed when it does
          not answer or ended. A link reaches one computer and stops there.
        </p>
        <div className="flex shrink-0 items-center gap-1">
          <Button size="icon-sm" variant="ghost" aria-label="Zoom out" onClick={() => zoomBy(0.8)}>
            <Icon name="minus" className="size-3.5" />
          </Button>
          <Button size="icon-sm" variant="ghost" aria-label="Zoom in" onClick={() => zoomBy(1.25)}>
            <Icon name="plus" className="size-3.5" />
          </Button>
          <Button
            size="sm"
            variant="ghost"
            aria-label="Fit the map to view"
            disabled={manual === null}
            onClick={() => setManual(null)}
          >
            Fit
          </Button>
        </div>
      </div>
      {details}
    </div>
  );
}

/** A line steps back while a search names neither of its ends. */
function dimmed(edge: MapEdge, matches: ReadonlySet<string> | null): boolean {
  return matches !== null && !matches.has(edge.from) && !matches.has(edge.to);
}

function Edge({
  edge,
  layout,
  screen,
  dimmed,
}: {
  edge: MapEdge;
  layout: readonly MapNode[];
  screen: (node: Pick<MapNode, "x" | "y">) => [number, number];
  dimmed: boolean;
}) {
  const from = layout.find((node) => node.id === edge.from);
  const to = layout.find((node) => node.id === edge.to);
  if (!from || !to) return null;
  const [x1, y1] = screen(from);
  const [x2, y2] = screen(to);
  // Two computers linked both ways get two lines, bent apart, each with its own arrow.
  const both = layout.find((node) => node.id === (edge.from === LOCAL_NODE ? edge.to : edge.from))?.kind === "both";
  const [mx, my] = [(x1 + x2) / 2, (y1 + y2) / 2];
  const length = Math.hypot(x2 - x1, y2 - y1) || 1;
  const bend = both ? 18 : 0;
  const [cx, cy] = [mx + (-(y2 - y1) / length) * bend, my + ((x2 - x1) / length) * bend];
  const broken = edge.tone === "danger" || edge.tone === "neutral";
  return (
    <g data-edge={edge.id} opacity={dimmed ? 0.25 : 1}>
      <path
        d={`M ${x1} ${y1} Q ${cx} ${cy} ${x2} ${y2}`}
        fill="none"
        stroke={TONE_COLOR[edge.tone]}
        strokeWidth={edge.width}
        strokeDasharray={broken && edge.id.startsWith("out:") ? "5 4" : undefined}
      >
        <title>{accessTitle(edge.access)}</title>
      </path>
      <circle cx={x2 + (cx - x2) * 0.22} cy={y2 + (cy - y2) * 0.22} r={2 + edge.width} fill={TONE_COLOR[edge.tone]} />
    </g>
  );
}

function Node({
  node,
  x,
  y,
  dimmed,
  ticked,
  focused,
  target,
  onClick,
}: {
  node: MapNode;
  x: number;
  y: number;
  dimmed: boolean;
  ticked: boolean;
  focused: boolean;
  target: boolean;
  onClick: (shift: boolean) => void;
}) {
  const t = useTranslation();
  const role =
    node.kind === "local"
      ? t("This computer")
      : node.kind === "in"
        ? "Links to this computer"
        : node.kind === "both"
          ? "Linked both ways"
          : "Linked from this computer";
  return (
    <button
      type="button"
      data-node={node.id}
      data-fleet-item=""
      aria-pressed={node.kind === "local" ? undefined : ticked}
      aria-current={focused ? "true" : undefined}
      aria-label={`${node.label}. ${role}. ${node.detail}`}
      title={node.detail}
      className={`absolute flex max-w-40 -translate-1/2 flex-col items-center gap-0.5 rounded-control border bg-surface-raised px-2 py-1 text-xs shadow-resting press ${
        ticked || target
          ? "border-accent ring-1 ring-accent"
          : focused
            ? "border-foreground"
            : "border-border hover:border-border-strong"
      } ${dimmed ? "opacity-40" : ""}`}
      style={{ left: x, top: y }}
      onClick={(event) => onClick(event.shiftKey)}
    >
      <span className="flex items-center gap-1">
        <EnvironmentIcon name={node.icon} fallback={node.kind === "local" ? "desktop" : "laptop"} />
        <span aria-hidden className="size-1.5 rounded-full" style={{ background: TONE_COLOR[node.tone] }} />
      </span>
      <span className="max-w-36 truncate font-medium">{node.label}</span>
    </button>
  );
}
