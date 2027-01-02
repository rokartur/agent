// The map of Settings → Environments (HOST-10): this app, the computers it runs sessions on and the ones linked to
// them, in three columns, with a line from the computer that works to the one it works on, as thick as the access it
// has there. Zoom with the buttons, +, - and 0, or Ctrl/⌘ and the wheel; drag the empty map to pan; Shift-drag or
// Shift-click to select several; arrow keys move between computers; drag the plus of this computer onto another to
// link it. What the other computers sent is drawn as text. The layout is `mapOf` in the model.
// The look is adapted from T3 Code, apps/web/src/components/settings/EnvironmentsMap.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
// public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/button";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { SearchField } from "@rokartur/ui/search-field";
import { cn } from "cn";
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
  APP,
  CARD,
  FIT_MAX_SCALE,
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
  type MapHost,
  type MapNode,
  type Tone,
  type View,
} from "./linked-hosts-model";

const NO_HOSTS: readonly MapHost[] = [];
/** The canvas's width before it is measured, and in a test. */
const DEFAULT_WIDTH = 848;
const MAX_HEIGHT = 480;
/** A pointer that moved less than this between down and up clicked. */
const CLICK_SLOP = 4;

const TONE_TEXT: Record<Tone, string> = {
  success: "text-[var(--success-fill,var(--success))]",
  warning: "text-[var(--warning-fill,var(--warning))]",
  danger: "text-danger",
  neutral: "text-muted/60",
};
const TONE_DOT: Record<Tone, string> = {
  success: "bg-success",
  warning: "bg-warning",
  danger: "bg-danger",
  neutral: "bg-muted/40",
};
const TOOL =
  "grid size-6 place-items-center rounded-md text-secondary outline-none hover:bg-surface-muted hover:text-foreground focus-visible:outline-2 focus-visible:outline-accent disabled:opacity-50";

type Drag =
  | { kind: "pan"; from: [number, number]; view: View; moved: boolean }
  | { kind: "box"; from: [number, number]; to: [number, number] }
  | { kind: "link"; at: [number, number]; moved: boolean };

export function LinkedMap({
  view,
  hosts = NO_HOSTS,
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
  /** The computers this app runs sessions on without a link. */
  hosts?: readonly MapHost[];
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
  const layout = useMemo(() => mapOf(view, hosts, t), [view, hosts, t]);
  const [width, setWidth] = useState(DEFAULT_WIDTH);
  const [manual, setManual] = useState<View | null>(null);
  const [query, setQuery] = useState("");
  const [drag, setDrag] = useState<Drag | null>(null);
  const canvas = useRef<HTMLDivElement | null>(null);
  const keys = useId();
  const bounds = boundsOf(layout.nodes);
  const height = Math.min(MAX_HEIGHT, bounds.height * Math.min(FIT_MAX_SCALE, width / bounds.width));
  const shown = manual ?? fit(bounds, width, height);
  const matches = query.trim() ? mapMatches(layout.nodes, query) : null;
  const linkable = new Set(
    layout.nodes.filter((node) => node.kind !== "local" && node.kind !== "host").map((node) => node.id),
  );

  useEffect(() => {
    const element = canvas.current;
    if (!element || typeof ResizeObserver === "undefined") return;
    const observer = new ResizeObserver(([entry]) => {
      if (entry && entry.contentRect.width > 0) setWidth(entry.contentRect.width);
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

  const pointer = (event: PointerEvent<HTMLElement>): [number, number] => {
    const box = canvas.current?.getBoundingClientRect();
    return [event.clientX - (box?.left ?? 0), event.clientY - (box?.top ?? 0)];
  };
  const inScene = ([x, y]: [number, number]): [number, number] => [
    (x - shown.x) / shown.scale,
    (y - shown.y) / shown.scale,
  ];
  const zoomBy = (factor: number) => setManual(zoom(shown, factor, width / 2, height / 2));
  const centre = (node: MapNode) =>
    setManual({
      scale: shown.scale,
      x: width / 2 - node.x * shown.scale,
      y: height / 2 - node.y * shown.scale,
    });
  const focusNode = (id: string) => {
    canvas.current?.querySelector<HTMLElement>(`[data-node="${CSS.escape(id)}"]`)?.focus({ preventScroll: true });
  };
  const nodeAt = (at: [number, number]) => {
    const [x, y] = inScene(at);
    return (
      layout.nodes.find(
        (node) =>
          node.id !== LOCAL_NODE && Math.abs(x - node.x) <= CARD.width / 2 && Math.abs(y - node.y) <= CARD.height / 2,
      ) ?? null
    );
  };
  const tick = (id: string) => {
    const next = new Set(selected);
    if (next.has(id)) next.delete(id);
    else next.add(id);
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
      const inside = inRectangle(layout.nodes, shown, drag.from, drag.to).filter((id) => linkable.has(id));
      onSelect([...new Set([...selected, ...inside])]);
    } else if (drag.kind === "pan" && !drag.moved) {
      onFocus(null);
    } else if (drag.kind === "link") {
      onLink(drag.moved ? nodeAt(pointer(event)) : null);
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
    else if (event.key === " " && current && linkable.has(current)) {
      event.preventDefault();
      tick(current);
    } else if (event.key === "Escape" && selected.size) {
      event.preventDefault();
      onSelect([]);
    }
  };

  const local = layout.nodes[0]!;
  const box =
    drag?.kind === "box"
      ? {
          left: Math.min(drag.from[0], drag.to[0]),
          top: Math.min(drag.from[1], drag.to[1]),
          width: Math.abs(drag.to[0] - drag.from[0]),
          height: Math.abs(drag.to[1] - drag.from[1]),
        }
      : null;
  const linking = drag?.kind === "link" && drag.moved ? drag.at : null;
  const over = linking && nodeAt(linking);
  const links = view.links.length;
  const linksOut =
    links === 0 ? t("No links out") : links === 1 ? t("1 link out") : t("{count} links out", { count: links });
  const machines = layout.nodes.length;
  const machinesText = machines === 1 ? t("1 machine") : t("{count} machines", { count: machines });
  const drawn = layout.edges.length;
  const linksText = drawn === 0 ? t("no links") : drawn === 1 ? t("1 link") : t("{count} links", { count: drawn });
  return (
    <div className="overflow-clip rounded-[inherit]">
      <div className="flex flex-wrap items-center gap-x-3 gap-y-1.5 border-b border-border/60 bg-background/50 px-3 py-1.5">
        <div className="w-48">
          <SearchField
            label={t("Find a machine on the map")}
            hideLabel
            placeholder={t("Find a machine")}
            value={query}
            onValueChange={setQuery}
            onKeyDown={(event) => {
              const first = matches && layout.nodes.find((node) => matches.has(node.id));
              if (event.key !== "Enter" || !first) return;
              event.preventDefault();
              centre(first);
              focusNode(first.id);
            }}
          />
        </div>
        <p role="status" className="min-w-0 text-xs text-muted">
          {matches === null
            ? ""
            : matches.size === 0
              ? t("No machine by that name")
              : matches.size === 1
                ? t("1 match")
                : t("{count} matches", { count: matches.size })}
        </p>
        <div className="ml-auto flex items-center gap-2">
          {selected.size > 0 && (
            <span className="flex items-center gap-1 text-xs">
              <span role="status">{t("{n} selected", { n: selected.size })}</span>
              <Button
                size="sm"
                variant="ghost"
                className="pointer-fine:min-h-6! px-2 text-xs"
                onClick={() => onSelect([])}
              >
                {t("Clear")}
              </Button>
            </span>
          )}
          {!locked && (
            <Button
              size="sm"
              variant="secondary"
              className="pointer-fine:min-h-6! px-2 text-xs"
              title={t("Shift-click or Shift-drag to select several")}
              onClick={() => onLinkSeveral([...selected])}
            >
              {t("Link several…")}
            </Button>
          )}
          <Popover>
            <PopoverTrigger aria-label={t("How to use the map")} className={TOOL}>
              <Icon name="circle-question-mark" className="size-3.5" />
            </PopoverTrigger>
            <PopoverContent align="end" className="w-72 p-3">
              <ul className="list-disc space-y-1 pl-4 text-xs text-muted">
                <li>{t("Select a machine to manage it.")}</li>
                <li>{t("Drag a plus onto a machine to link them.")}</li>
                <li>{t("Shift-click or Shift-drag to select several")}</li>
                <li>{t("A link reaches one machine and stops there.")}</li>
              </ul>
            </PopoverContent>
          </Popover>
        </div>
      </div>
      <div
        ref={canvas}
        role="group"
        aria-label={t("Map of your machines")}
        aria-describedby={keys}
        data-dragging={drag ? "" : undefined}
        className="relative cursor-grab touch-none overflow-clip bg-background/50 select-none data-dragging:cursor-grabbing"
        style={{
          height,
          backgroundImage:
            "radial-gradient(circle, color-mix(in srgb, var(--foreground) 12%, transparent) 1px, transparent 1.5px)",
          backgroundSize: `${28 * shown.scale}px ${28 * shown.scale}px`,
          backgroundPosition: `${shown.x}px ${shown.y}px`,
        }}
        onPointerDown={onPointerDown}
        onPointerMove={onPointerMove}
        onPointerUp={(event) => onPointerUp(event, false)}
        onPointerCancel={(event) => onPointerUp(event, true)}
        onKeyDown={onKeyDown}
      >
        <div
          className="absolute top-0 left-0 origin-top-left"
          style={{ transform: `translate(${shown.x}px, ${shown.y}px) scale(${shown.scale})` }}
        >
          {layout.columns.map((column) => (
            <p
              key={column.title}
              aria-hidden
              className="absolute text-[0.6875rem] leading-4 font-medium whitespace-nowrap text-muted"
              style={{ left: column.x, top: bounds.y + 43 }}
            >
              {column.title}
            </p>
          ))}
          <svg aria-hidden width={1} height={1} fill="none" className="pointer-events-none absolute overflow-visible">
            {layout.routes.map((route) => {
              const to = layout.nodes.find((node) => node.id === route.to)!;
              const end = to.x - CARD.width / 2;
              const middle = (APP.width + end) / 2;
              return (
                <path
                  key={route.to}
                  d={`M${APP.width} 0C${middle} 0 ${middle} ${to.y} ${end} ${to.y}`}
                  stroke="currentColor"
                  strokeWidth={route.tone === "success" ? 1.75 : 1}
                  strokeDasharray={route.tone === "success" ? undefined : "4 4"}
                  className={TONE_TEXT[route.tone]}
                />
              );
            })}
            {layout.edges.map((edge) => (
              <Edge key={edge.id} edge={edge} nodes={layout.nodes} dimmed={dimmed(edge, matches)} />
            ))}
            {linking && (
              <path
                d={`M${local.x + CARD.width / 2} ${local.y}L${inScene(linking).join(" ")}`}
                stroke="currentColor"
                strokeWidth={1.75}
                strokeDasharray="5 4"
                className="text-accent"
              />
            )}
          </svg>
          {layout.routes.map((route) => {
            const to = layout.nodes.find((node) => node.id === route.to)!;
            return (
              <span
                key={route.to}
                aria-hidden
                className={cn(
                  "absolute -translate-1/2 rounded-full border bg-background px-3.5 py-1 text-[0.6875rem] leading-none whitespace-nowrap",
                  route.tone === "success"
                    ? "border-success/70 font-medium text-foreground"
                    : "border-dashed border-border text-muted",
                )}
                style={{ left: APP.width + (to.x - CARD.width / 2 - APP.width) * 0.7, top: to.y * 0.8 }}
              >
                {route.label}
              </span>
            );
          })}
          <span
            className="absolute flex items-center gap-2 rounded-full border border-foreground/25 bg-surface-raised px-3.5 text-xs font-semibold"
            style={{ left: 0, top: -APP.height / 2, ...APP }}
          >
            <Icon name="panel-top" className="size-4 text-muted" />
            {t("This device")}
          </span>
          {layout.nodes.map((node) => (
            <Node
              key={node.id}
              node={node}
              state={node.kind === "local" ? linksOut : node.detail}
              dimmed={matches !== null && !matches.has(node.id)}
              ticked={selected.has(node.id)}
              focused={focus === node.id}
              target={over?.id === node.id}
              onClick={(shift) => {
                if (shift && linkable.has(node.id)) tick(node.id);
                else onFocus(focus === node.id ? null : node.id);
              }}
            />
          ))}
          {!locked && (
            <button
              type="button"
              aria-label={t("Link {label} to another machine", { label: local.label })}
              className="absolute flex size-4.5 -translate-1/2 cursor-crosshair touch-none items-center justify-center rounded-full bg-accent text-accent-foreground outline-none hover:scale-110 focus-visible:ring-2 focus-visible:ring-foreground motion-safe:transition-transform motion-safe:duration-150"
              style={{ left: local.x + CARD.width / 2, top: local.y }}
              onPointerDown={(event) => {
                if (event.button !== 0) return;
                event.stopPropagation();
                canvas.current?.setPointerCapture(event.pointerId);
                setDrag({ kind: "link", at: pointer(event), moved: false });
              }}
              onClick={(event) => {
                // A drag ends here too: only a click made with the keyboard links by itself.
                if (event.detail === 0) onLink(null);
              }}
            >
              <Icon name="plus" className="size-3" />
            </button>
          )}
        </div>
        {box && (
          <div
            aria-hidden
            style={box}
            className="pointer-events-none absolute rounded-sm border border-accent bg-accent/10"
          />
        )}
        <p id={keys} className="sr-only">
          {t(
            "Arrow keys move between machines. Enter opens a machine's details, with its routes and links. Space selects a machine for linking several at once. Tab from an environment reaches its link button. Plus and minus zoom, zero fits the map.",
          )}
        </p>
      </div>
      <div className="flex items-center justify-between gap-3 border-t border-border/60 bg-background/50 px-3 py-1">
        <Legend />
        <div className="flex shrink-0 items-center gap-1 rounded-control border border-border/60 bg-surface-raised p-0.5">
          <button type="button" aria-label={t("Zoom out")} className={TOOL} onClick={() => zoomBy(0.8)}>
            <Icon name="minus" className="size-3.5" />
          </button>
          <button type="button" aria-label={t("Zoom in")} className={TOOL} onClick={() => zoomBy(1.25)}>
            <Icon name="plus" className="size-3.5" />
          </button>
          <button
            type="button"
            aria-label={t("Fit the map to view")}
            className={TOOL}
            disabled={manual === null}
            onClick={() => setManual(null)}
          >
            <Icon name="maximize" className="size-3.5" />
          </button>
        </div>
      </div>
      <div className="min-h-20 border-t border-border/60">
        {details ?? (
          <p className="px-4 py-3.5 text-sm font-medium">
            {machinesText}, {linksText}
          </p>
        )}
      </div>
    </div>
  );
}

function Legend() {
  const t = useTranslation();
  const line = (label: string, tone: string, width: number, dash?: string) => (
    <li className="flex items-center gap-1.5">
      <svg aria-hidden viewBox="0 0 18 4" className={cn("h-1 w-4.5", tone)}>
        <path d="M0 2H18" stroke="currentColor" strokeWidth={width} strokeDasharray={dash} />
      </svg>
      {label}
    </li>
  );
  return (
    <ul
      aria-label={t("How to read the lines")}
      className="flex min-w-0 items-center gap-x-3 overflow-clip text-[0.6875rem] leading-4 whitespace-nowrap text-muted"
    >
      {line(t("In use"), TONE_TEXT.success, 2)}
      {line(t("Offline"), TONE_TEXT.neutral, 1.25, "4 4")}
      <li className="flex items-center gap-1.5">
        <svg aria-hidden viewBox="0 0 22 6" className="h-1.5 w-5.5 text-foreground/70">
          <path d="M0 3L22 0.5V5.5Z" fill="currentColor" />
        </svg>
        {t("Link")}
      </li>
    </ul>
  );
}

/** A line steps back while a search names neither of its ends. */
function dimmed(edge: MapEdge, matches: ReadonlySet<string> | null): boolean {
  return matches !== null && !matches.has(edge.from) && !matches.has(edge.to);
}

function Edge({ edge, nodes, dimmed }: { edge: MapEdge; nodes: readonly MapNode[]; dimmed: boolean }) {
  const t = useTranslation();
  const out = edge.from === LOCAL_NODE;
  const local = nodes[0]!;
  const other = nodes.find((node) => node.id === (out ? edge.to : edge.from))!;
  // Two computers linked both ways get two lines, one over the other, each with its own arrow.
  const lane = other.kind === "both" ? (out ? -8 : 8) : 0;
  const left = local.x + CARD.width / 2;
  const right = other.x - CARD.width / 2;
  const middle = (left + right) / 2;
  const [tip, y, back] = out ? [right, other.y + lane, -7] : [left, local.y + lane, 7];
  const broken = edge.tone === "danger" || edge.tone === "neutral";
  return (
    <g
      data-edge={edge.id}
      opacity={dimmed ? 0.25 : 1}
      className={edge.tone === "danger" || edge.tone === "warning" ? TONE_TEXT[edge.tone] : "text-foreground/70"}
    >
      <path
        d={`M${left} ${local.y + lane}C${middle} ${local.y + lane} ${middle} ${other.y + lane} ${right} ${other.y + lane}`}
        stroke="currentColor"
        strokeWidth={edge.width}
        strokeDasharray={broken && out ? "4 4" : undefined}
      >
        <title>{t(accessTitle(edge.access))}</title>
      </path>
      <path d={`M${tip + back} ${y - 4}L${tip} ${y}L${tip + back} ${y + 4}Z`} fill="currentColor" />
    </g>
  );
}

function Node({
  node,
  state,
  dimmed,
  ticked,
  focused,
  target,
  onClick,
}: {
  node: MapNode;
  state: string;
  dimmed: boolean;
  ticked: boolean;
  focused: boolean;
  target: boolean;
  onClick: (shift: boolean) => void;
}) {
  const t = useTranslation();
  const role = {
    local: t("This computer"),
    host: t("Environment"),
    in: t("Links to this computer"),
    both: t("Linked both ways"),
    out: t("Linked from this computer"),
  }[node.kind];
  return (
    <button
      type="button"
      data-node={node.id}
      data-fleet-item=""
      aria-pressed={node.kind === "local" || node.kind === "host" ? undefined : ticked}
      aria-current={focused ? "true" : undefined}
      aria-label={`${node.label}. ${role}. ${state}`}
      title={state}
      className={cn(
        "absolute flex -translate-1/2 cursor-pointer items-center gap-2 rounded-control border bg-surface-raised px-2.5 text-left shadow-resting outline-none hover:border-foreground/45 focus-visible:outline-2 focus-visible:outline-accent",
        ticked || target || focused ? "border-accent ring-1 ring-accent" : "border-foreground/20",
        dimmed && "opacity-40",
      )}
      style={{ left: node.x, top: node.y, ...CARD }}
      onClick={(event) => onClick(event.shiftKey)}
    >
      <span className="relative flex size-7 shrink-0 items-center justify-center rounded-md bg-surface-muted text-foreground/80">
        <EnvironmentIcon
          name={node.icon}
          fallback={node.kind === "local" ? "desktop" : "laptop"}
          className="size-3.5"
        />
        <span
          aria-hidden
          className={cn(
            "absolute -right-1 -bottom-1 size-2.5 rounded-full border-2 border-surface-raised",
            TONE_DOT[node.tone],
          )}
        />
      </span>
      <span className="min-w-0 flex-1 pr-1.5">
        <span className="line-clamp-2 text-xs leading-4 font-semibold [overflow-wrap:anywhere]">{node.label}</span>
        <span className="block truncate text-[0.6875rem] leading-4 text-muted">{state}</span>
      </span>
    </button>
  );
}
