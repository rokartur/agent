// The sidebar's rows and headings, as T3 Code 0.1.18 (6517, MIT) draws them in `SidebarThreadRow.tsx`,
// `SidebarDraftBlock.tsx`, `SidebarProjectFolderHeader.tsx`, `SidebarThreadGroup.tsx` and `SidebarListMarkers.tsx`: a
// card with the project and the status on top, the title in the middle and the machine and agent below; a
// one-line row in a project folder; an outline row under a thread group. They only draw: the list in sidebar.tsx
// lays them out, drags them and opens their menus.
import { lines, itemId, resolveLayout, type StoredLayout } from "./sidebar-layout";
import { cn } from "cn";
import {
  Fragment,
  useLayoutEffect,
  useRef,
  useState,
  type CSSProperties,
  type KeyboardEvent,
  type MouseEvent,
  type PointerEvent,
  type ReactNode,
} from "react";
import { Figure } from "./bots-figure";
import { brands } from "./brands";
import { groupGlyphs } from "./project-glyphs";
import { parseProjectIcon } from "./project-icon";
import { Brand, Icon } from "./icon";
import { msg, useLocale, useTranslation } from "./internationalization";
import type { IconName } from "../icons";
import type { Status } from "./ipc";
import { ease, ms, pauseOffscreen, play } from "./motion";
import {
  projectColor,
  projectMonogram,
  snoozeWakeLabel,
  type ListSection,
  type ResolvedSnoozePreset,
  type ThreadGroup,
  type ThreadRow,
} from "./sidebar-model";

export type Modifiers = { metaKey: boolean; ctrlKey: boolean; shiftKey: boolean };
/** Where a menu opens: at the pointer, or beside an element for the keyboard (BAR-46). */
export type MenuAnchor = { x: number; y: number } | Element;
export type MenuKind = "row" | "snooze";
export type SweepAction = "settle" | "unsettle" | "unsnooze";

export type RowHandlers = {
  pressure?: string[];
  onClick: (id: string, event: Modifiers) => void;
  onMenu: (id: string, anchor: MenuAnchor, kind?: MenuKind) => void;
  onSettle: (id: string) => void;
  onUnsettle: (id: string) => void;
  onWake: (id: string) => void;
  onSnooze: (id: string, until: string) => void;
  onCustomSnooze: (id: string) => void;
  onDismissWoke: (id: string) => void;
  onDiscard: (id: string) => void;
  onUnpin: (id: string) => void;
  /** Commits a new title, or cancels the rename with null. */
  onRename: (id: string, title: string | null) => void;
  onStartRename?: (id: string) => void;
  onToggleChildren: (id: string, expand?: boolean) => void;
  onDropFiles: (id: string, event: DragEvent) => void;
  /** A press on Settle, Un-settle or Wake, which a drag over more rows turns into a sweep (BAR-32). */
  onSweepStart: (id: string, action: SweepAction, event: PointerEvent) => void;
};

export const STATUS_LABELS: Record<Status, string> = {
  needs_you: "Needs you",
  failed: "Failed",
  done: "Done",
  working: "Working",
  waiting: "Waiting",
  starting: "Starting",
  idle: "Idle",
  asleep: msg("Asleep"),
};

type Look = Status | "woke";
const LOOKS: Record<Look, [icon: IconName | null, tone: string]> = {
  working: [null, "sb-tone-muted"],
  starting: ["loader", "sb-tone-strong"],
  needs_you: ["circle-question-mark", "sb-tone-warning"],
  done: ["circle-check", "sb-tone-success"],
  failed: ["circle-x", "sb-tone-danger"],
  waiting: ["bell", "sb-tone-muted"],
  idle: ["message-circle", "sb-tone-muted"],
  asleep: ["moon", "sb-tone-muted"],
  woke: ["bell", "sb-tone-info"],
};

/** `now`, `5m`, `3h`, `2d`: core's `ago`, for times the client keeps. */
export function compactAgo(at: number, now: number) {
  const minutes = Math.max(0, Math.floor((now - at) / 60_000));
  if (minutes === 0) return "now";
  if (minutes < 60) return `${minutes}m`;
  if (minutes < 1440) return `${Math.floor(minutes / 60)}h`;
  return `${Math.floor(minutes / 1440)}d`;
}

/** One glyph per status, the same in a row, a card and the bell (BAR-26). `woke`: its snooze ended, which it says instead. */
export function StatusGlyph({ status, woke = false }: { status: Status; woke?: boolean }) {
  const t = useTranslation();
  const look = woke ? "woke" : status;
  // `IconSwap` in CSS: with its motion components in every row a list of 3,000 took twice as long to scroll and fold.
  const [swap, setSwap] = useState<{ to: Look; from?: Look }>({ to: look });
  if (swap.to !== look) setSwap({ to: look, from: swap.to });
  const [, tone] = LOOKS[look];
  const asks = look === "needs_you";
  return (
    <span
      role="img"
      aria-label={t(woke ? "Woke" : STATUS_LABELS[status])}
      data-status={woke ? undefined : status}
      className={cn("sb-glyph", tone)}
      onAnimationEnd={({ animationName }) =>
        animationName === (asks ? "sb-ping" : "sb-look-in") && setSwap({ to: look })
      }
    >
      <Look key={look} look={look} className={swap.from && "sb-look-in"} />
      {swap.from && <Look key={`${swap.from} goes`} look={swap.from} className="sb-look-out" />}
      {swap.from && asks && <span className="sb-ping" />}
    </span>
  );
}

function Look({ look, className }: { look: Look; className?: string }) {
  const [icon, tone] = LOOKS[look];
  return (
    <span className={cn("sb-look", tone, className)}>
      {icon ? (
        <Icon name={icon} className={look === "woke" ? "size-3" : "size-3.5"} />
      ) : (
        <span ref={pauseOffscreen} className="sb-spinner" />
      )}
    </span>
  );
}

const graphemes = new Intl.Segmenter(undefined, { granularity: "grapheme" });

/** Whether a row steps back, as T3's `shouldRecedeThreadListRow`: busy, which also dims it, or read with nothing new. */
export function recedes(
  row: Pick<ThreadRow, "status" | "info">,
  state: { current: boolean; picked: boolean; woke: boolean },
): "working" | "quiet" | null {
  if (state.current || state.picked) return null;
  switch (row.status) {
    case "working":
    case "starting":
      return "working";
    case "waiting":
      return "quiet";
    case "idle":
    case "asleep":
      return row.info?.unread || state.woke ? null : "quiet";
    default:
      // Done is unread; Needs you and Failed ask for the user.
      return null;
  }
}

/** Whose session a row is. */
function BotMark({ bot }: { bot: { name: string; avatar: number } }) {
  return (
    <span role="img" aria-label={bot.name} title={bot.name} className="sb-bot">
      <Figure avatar={bot.avatar} size={14} />
    </span>
  );
}

/** A project's icon: its emoji or image, else T3's two-letter monogram; a session without a project shows a sheet. */
export function ProjectMark({
  label,
  icon,
  scratch,
  className,
}: {
  label: string;
  icon: string | null | undefined;
  scratch?: boolean;
  className?: string;
}) {
  const own = parseProjectIcon(icon);
  if (own?.kind === "glyph")
    return (
      <span className={cn("sb-mark", className)} data-glyph={own.name} data-color={own.color ?? undefined} aria-hidden>
        <Icon name={own.name} className="size-full" />
      </span>
    );
  if (own?.kind === "image")
    return (
      <span className={cn("sb-mark sb-mark-image", className)} aria-hidden>
        <img src={own.src} alt="" />
      </span>
    );
  if (own?.kind === "emoji")
    return (
      <span className={cn("sb-mark sb-mark-emoji", className)} aria-hidden>
        {own.emoji}
      </span>
    );
  if (scratch && !own)
    return (
      <span className={cn("sb-mark sb-mark-scratch", className)} data-scratch="true" aria-hidden>
        <Icon name="file-text" className="size-3" />
      </span>
    );
  // T3's `ProjectMonogram`: a tinted 16-unit tile, its letters squeezed to one or two glyph widths.
  const text = own?.text ?? projectMonogram(label);
  const one = [...graphemes.segment(text)].length === 1;
  return (
    <span className={cn("sb-mark sb-monogram", className)} data-color={own?.color ?? projectColor(label)} aria-hidden>
      <svg viewBox="0 0 16 16">
        <text
          x="8"
          y="10.8"
          textAnchor="middle"
          fill="currentColor"
          fontSize="8.25"
          fontWeight="700"
          textLength={one ? 6 : 12}
          lengthAdjust="spacingAndGlyphs"
          textRendering="geometricPrecision"
        >
          {text}
        </text>
      </svg>
    </span>
  );
}

/** A color picked outside the palette, as the variable the palette's names set in sidebar.css. */
export const customColor = (color: string | null | undefined) =>
  color && /^#[a-f0-9]{6}$/i.test(color) ? ({ "--sb-color": color } as CSSProperties) : undefined;

/** A thread group's icon in its color: a glyph, an emoji or a monogram. */
export function GroupMark({ icon, color, className }: Pick<ThreadGroup, "icon" | "color"> & { className?: string }) {
  const glyph = Object.values(groupGlyphs)
    .flat()
    .find((name) => icon === "iconly:" + name);
  return (
    <span
      className={cn("sb-group-icon", className)}
      data-color={color ?? undefined}
      data-glyph={glyph}
      style={customColor(color)}
      aria-hidden
    >
      {icon && !icon.startsWith("iconly:") ? icon : <Icon name={glyph ?? "layers"} className="size-[1.15em]" />}
    </span>
  );
}

/** The accent a session kept for its agent, when it is a color. */
export const agentColor = (accent: unknown) =>
  typeof accent === "string" && /^#[a-f0-9]{6}$/i.test(accent) ? accent : undefined;

function AgentMark({ agent, accent }: { agent: string; accent?: unknown }) {
  const color = agentColor(accent);
  return (
    <span
      className="sb-agent"
      title={agent}
      data-agent-accent={color}
      style={color ? { color, boxShadow: "inset 0 -2px " + color } : undefined}
    >
      <Brand name={brands[agent] ? agent : "agent"} className="size-3.5" />
    </span>
  );
}

function stopped(handler: () => void) {
  return (event: MouseEvent) => {
    event.preventDefault();
    event.stopPropagation();
    handler();
  };
}

/** The title's field while renaming: Enter or leaving it saves, Escape keeps the old title (BAR-45). */
function RenameField({ id, title, onRename }: { id: string; title: string; onRename: RowHandlers["onRename"] }) {
  const t = useTranslation();
  const done = useRef(false);
  const finish = (value: string | null) => {
    if (done.current) return;
    done.current = true;
    const next = value?.trim();
    onRename(id, next && next !== title ? next : null);
  };
  return (
    <input
      aria-label={t("Thread title")}
      dir="auto"
      className="sb-rename"
      defaultValue={title}
      // oxlint-disable-next-line jsx-a11y/no-autofocus -- the rename starts from F2 or the menu, which asked for the field.
      autoFocus
      onFocus={(event) => event.currentTarget.select()}
      onClick={(event) => event.stopPropagation()}
      onKeyDown={(event) => {
        event.stopPropagation();
        if (event.nativeEvent.isComposing || event.nativeEvent.keyCode === 229) return;
        if (event.key === "Enter") finish(event.currentTarget.value);
        else if (event.key === "Escape") finish(null);
      }}
      onBlur={(event) => finish(event.currentTarget.value)}
    />
  );
}

export type ThreadCardProps = {
  rowLayout?: StoredLayout;
  row: ThreadRow;
  section: ListSection;
  /** A card in the inbox, a one-line row in a project folder, or an outline row under a thread group. */
  variant: "card" | "folder" | "outline";
  /** Folder rows on two lines (`boringSidebarMultilineRows`). */
  multiline?: boolean;
  depth?: number;
  current: boolean;
  picked: boolean;
  now: number;
  presets: ResolvedSnoozePreset[];
  renaming: boolean;
  woke: boolean;
  projectIcon?: string | null;
  /** The group's color behind an outline row (`sidebarThreadGroupTint`). */
  tint?: string | null;
  lastInGroup?: boolean;
  /** The group's line leads through this row to the open thread, or ends at it. */
  trail?: "through" | "end";
  /** The open thread a folded group keeps, over the others. */
  stacked?: boolean;
  /** ADE's toggle under a parent: its crew, or its folded children. */
  childToggle?: string | null;
  /** Picked by a settle sweep, or the row a drag lands on. */
  sweeping?: boolean;
  dropTarget?: boolean;
  /** Archived or read-only: no controls change it and it is not dragged. */
  readOnly?: boolean;
  /** The bot the session belongs to. */
  bot?: { name: string; avatar: number };
  handlers: RowHandlers;
};

export function ThreadCard(props: ThreadCardProps) {
  const t = useTranslation();
  const { row, section, variant, handlers, current } = props;
  const locale = useLocale();
  const info = row.info;
  // A turn that runs, failed or needs the user outranks the wake that let it back.
  const woke = props.woke && (row.status === "idle" || row.status === "asleep" || row.status === "done");
  const unsentDraft = !!info?.draft && !row.draft;
  const pinned = section === "pinned" || row.section === "pinned";
  const recede = recedes(row, { current, picked: props.picked, woke: props.woke });
  const time =
    section === "snoozed"
      ? snoozeWakeLabel(info?.sidebar.snoozedUntil, props.now, locale)
      : section === "settled" && typeof info?.sidebar.settledAt === "string"
        ? t(compactAgo(Date.parse(info.sidebar.settledAt), props.now))
        : t(row.ago);
  const glyph = <StatusGlyph status={row.status} woke={woke} />;
  const sweep = (action: SweepAction) => (event: PointerEvent) => {
    if (event.button === 0) handlers.onSweepStart(row.id, action, event);
  };
  const controls = props.readOnly ? null : section === "snoozed" ? (
    <button
      type="button"
      aria-label={t("Wake thread now")}
      title={t("Wake thread now")}
      className="sb-control"
      onPointerDown={sweep("unsnooze")}
      onClick={stopped(() => handlers.onWake(row.id))}
    >
      <Icon name="sun" className="size-3.5" />
    </button>
  ) : section === "settled" ? (
    <button
      type="button"
      aria-label={t("Un-settle thread")}
      title={t("Un-settle thread")}
      className="sb-control"
      onPointerDown={sweep("unsettle")}
      onClick={stopped(() => handlers.onUnsettle(row.id))}
    >
      <Icon name="undo-2" className="size-3.5" />
    </button>
  ) : (
    <>
      {unsentDraft && (
        <button
          type="button"
          aria-label={t("Discard draft")}
          title={t("Discard draft")}
          className="sb-control"
          onClick={stopped(() => handlers.onDiscard(row.id))}
        >
          <Icon name="close" className="size-3.5" />
        </button>
      )}
      <button
        type="button"
        aria-label={props.woke ? t("Woke from snooze") : t("Snooze thread")}
        title={props.woke ? t("Woke from snooze") : t("Snooze thread")}
        aria-haspopup="menu"
        className={cn("sb-control", props.woke && "sb-tone-info")}
        onClick={(event) => {
          event.preventDefault();
          event.stopPropagation();
          handlers.onMenu(row.id, event.currentTarget, "snooze");
        }}
      >
        <Icon name={props.woke ? "bell" : "clock"} className="size-3" />
      </button>
      <button
        type="button"
        aria-label={t("Settle thread")}
        title={t("Settle thread")}
        className="sb-control sb-settle"
        onPointerDown={sweep("settle")}
        onClick={stopped(() => handlers.onSettle(row.id))}
      >
        <Icon name="check" className="size-3.5" />
      </button>
    </>
  );
  const pin =
    pinned &&
    (props.readOnly ? (
      <span role="img" aria-label={t("Pinned")} className="sb-pin">
        <Icon name="pin" className="size-3" />
      </span>
    ) : (
      <button
        type="button"
        aria-label={t("Unpin thread")}
        title={t("Unpin thread")}
        className="sb-pin"
        onClick={stopped(() => handlers.onUnpin(row.id))}
      >
        <Icon name="pin" className="size-3" />
      </button>
    ));
  const draftMark = unsentDraft && (
    <span role="img" aria-label={t("Unsent draft")} title={t("Unsent draft")} className="sb-pen">
      <Icon name="pencil" className="size-3" />
    </span>
  );
  const title = props.renaming ? (
    <RenameField id={row.id} title={row.title} onRename={handlers.onRename} />
  ) : (
    <span className="sb-title">{info?.titled === false ? t("New thread") : row.title}</span>
  );
  const extraState = row.state && row.state !== STATUS_LABELS[row.status] ? row.state : null;
  const pressureMark = handlers.pressure?.includes(row.id) && (
    <span role="img" aria-label={t("High resource use")} title={t("High resource use")}>
      <Icon name="triangle-alert" className="size-3.5 text-warning" />
    </span>
  );
  const environment = info?.host && (
    <span className="sb-environment" title={info.host}>
      <Icon name="hard-drive" className="size-3.5" />
      <span className="truncate">{info.host}</span>
    </span>
  );
  // What the thread waits for or failed on, else where it belongs.
  const context = (
    <span className="sb-project">
      {extraState ?? (props.bot ? `${props.bot.name} · ${row.project_label}` : row.project_label)}
    </span>
  );
  const slot = (
    <span className="sb-slot" data-controls={controls ? "true" : undefined}>
      <span className="sb-slot-label sb-time">{time}</span>
      {controls && <span className="sb-controls">{controls}</span>}
    </span>
  );
  const onKeyDown = (event: KeyboardEvent) => {
    if (event.target !== event.currentTarget) return;
    if (event.key === "Enter" || event.key === " ") {
      event.preventDefault();
      handlers.onClick(row.id, event);
    } else if (event.key === "F2" && !props.readOnly) {
      event.preventDefault();
      handlers.onStartRename?.(row.id);
    } else if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
      event.preventDefault();
      handlers.onMenu(row.id, event.currentTarget);
    }
  };
  const surface = {
    role: "button",
    tabIndex: 0,
    "data-session": row.id,
    "data-section": section,
    // Not `data-recede`: the kit blurs that behind an open dialog.
    "data-dim": recede ?? undefined,
    "data-unsent": unsentDraft ? "true" : undefined,
    "data-sweeping": props.sweeping ? "true" : undefined,
    "data-drop": props.dropTarget ? "true" : undefined,
    "aria-current": current ? ("true" as const) : undefined,
    "aria-pressed": props.picked,
    draggable: !props.readOnly && !props.renaming,
    onClick: (event: MouseEvent) => {
      event.preventDefault();
      event.stopPropagation();
      handlers.onClick(row.id, event);
    },
    onDoubleClick: (event: MouseEvent) => {
      if (props.readOnly || (event.target as HTMLElement).closest("button")) return;
      handlers.onStartRename?.(row.id);
    },
    onContextMenu: (event: MouseEvent) => {
      event.preventDefault();
      event.stopPropagation();
      handlers.onMenu(row.id, { x: event.clientX, y: event.clientY });
    },
    onKeyDown,
  };
  const children = props.childToggle ? (
    <button
      type="button"
      className="sb-children press"
      onClick={(event) => {
        event.stopPropagation();
        handlers.onToggleChildren(row.id);
      }}
    >
      {props.childToggle}
    </button>
  ) : null;
  const wrap = (node: ReactNode) => (
    <div
      className={cn("sb-item", variant === "outline" && "sb-outline-item")}
      data-depth={props.depth ?? 0}
      data-last={props.lastInGroup ? "true" : undefined}
      data-color={props.tint ?? undefined}
      data-trail={props.trail}
      data-stacked={props.stacked ? "true" : undefined}
      style={customColor(props.tint)}
    >
      {variant === "outline" && <span aria-hidden className="sb-connector" />}
      {node}
      {children}
    </div>
  );

  const pr = info?.sidebar.pullRequestCard;
  const review =
    pr && typeof pr === "object" && "number" in pr && typeof pr.number === "number" && pr.number > 0 ? (
      <div className="sb-line sb-meta" data-testid="sidebar-pr-card">
        <Icon name="github" className="size-3 shrink-0" />
        <span className="truncate">
          {"label" in pr && typeof pr.label === "string" && pr.label ? pr.label : "#" + pr.number}{" "}
          {"branch" in pr && typeof pr.branch === "string" ? pr.branch : ""}
        </span>
        {"waiting" in pr && typeof pr.waiting === "string" && <span className="ml-auto truncate">{pr.waiting}</span>}
      </div>
    ) : null;
  const refs = (kind: string) =>
    info?.links
      .filter(([type]) => type === kind)
      .map(([, number]) => "#" + number)
      .join(", ");
  const branch = (compact: boolean) =>
    info?.branch && (
      <span className="sb-environment" title={info.branch}>
        <Icon name="git-branch" className="size-3.5" />
        {!compact && <span className="truncate">{info.branch}</span>}
      </span>
    );
  const custom = !!props.rowLayout && Object.keys(props.rowLayout).length > 0;
  if (variant === "outline" || (variant === "folder" && !custom)) {
    const multiline = variant === "outline" || !!props.multiline || !!review || !!extraState;
    const failure = row.status === "failed" && !props.bot && (extraState ?? t(STATUS_LABELS.failed));
    const pulls = !review && refs("pr");
    return wrap(
      <div
        {...surface}
        data-testid={variant === "outline" ? "sidebar-row-outline" : "sidebar-row-folder"}
        className={cn("sb-row", multiline ? "sb-row-two" : "sb-row-one", variant === "folder" && "sb-row-folder")}
      >
        <div className="sb-line">
          {glyph}
          {draftMark}
          {props.bot && <BotMark bot={props.bot} />}
          {pin}
          {pressureMark}
          {title}
          {slot}
        </div>
        {multiline && (
          <div className="sb-line sb-meta">
            {failure ? (
              <span className="sb-project sb-tone-danger">{failure}</span>
            ) : variant === "folder" && !extraState && !props.bot ? (
              branch(false)
            ) : (
              context
            )}
            <span className="sb-spacer" />
            {environment}
            {pulls && (
              <span className="sb-environment max-w-1/2 shrink-0">
                <Icon name="git-pull-request" className="size-3.5" />
                <span className="truncate">{pulls}</span>
              </span>
            )}
            <AgentMark agent={row.agent} accent={info?.sidebar.agentAccent} />
          </div>
        )}
        {review}
      </div>,
    );
  }
  const layout = resolveLayout(props.rowLayout ?? {});
  const terminals = info?.sidebar.terminalCount;
  const content = (token: string): ReactNode => {
    const compact = token.endsWith(":compact");
    switch (itemId(token)) {
      case "title":
        return <span className={cn("min-w-0 flex-1", token === "title:wrap" && "sb-wrap-title")}>{title}</span>;
      case "time":
        return slot;
      case "spacer":
        return <span className="sb-spacer" />;
      case "projectIcon":
        return props.bot ? (
          <BotMark bot={props.bot} />
        ) : (
          <ProjectMark label={row.project_label} icon={props.projectIcon} scratch={row.monogram === null} />
        );
      case "projectName":
        return context;
      case "agents":
        return <AgentMark agent={row.agent} accent={info?.sidebar.agentAccent} />;
      case "environment":
        return compact && info?.host ? (
          <span className="sb-environment" title={info.host}>
            <Icon name="hard-drive" className="size-3.5" />
          </span>
        ) : (
          environment
        );
      case "branch":
        return branch(compact);
      case "terminals":
        return (
          typeof terminals === "number" &&
          terminals > 0 && (
            <span className="inline-flex items-center gap-1">
              <Icon name="square-terminal" className="size-3" />
              {terminals}
            </span>
          )
        );
      case "subagents":
        return row.childCount > 0 && <span>{t("{count} subagents", { count: row.childCount })}</span>;
      case "pullRequest":
        return review ?? refs("pr");
      case "issues":
        return refs("issue");
    }
  };
  return wrap(
    <div
      {...surface}
      data-testid="sidebar-row-card"
      className={cn("sb-row sb-card", variant === "folder" && "sb-row-folder")}
    >
      {lines.map((line) => {
        if (line === "hidden") return null;
        const nodes = layout[line].map((token) => ({ token, node: content(token) }));
        if (
          line !== "top" &&
          !layout.keep?.includes(line) &&
          !nodes.some(({ token, node }) => token !== "spacer" && node)
        )
          return null;
        return (
          <div
            key={line}
            data-row-line={line}
            className={cn(
              "sb-line",
              line === "top" ? "sb-top" : "sb-meta",
              layout[line].some((t) => itemId(t) === "title") && "sb-title-line",
            )}
          >
            {line === "top" && (
              <>
                {glyph}
                {draftMark}
                {pin}
                {pressureMark}
              </>
            )}
            {nodes.map(({ node, token }, index) => (
              <Fragment key={token + index}>{node}</Fragment>
            ))}
            {line === "top" && layout.hidden.some((t) => itemId(t) === "time") && controls && (
              <span className="sb-slot" data-controls="true">
                <span className="sb-controls">{controls}</span>
              </span>
            )}
          </div>
        );
      })}
      {!custom && review}
    </div>,
  );
}

/** An unsent draft above the threads: pen, project and Discard on top, the prompt below (BAR-20, BAR-22). */
export function DraftRow({
  row,
  current,
  picked = false,
  projectIcon,
  handlers,
}: {
  row: ThreadRow;
  current: boolean;
  picked?: boolean;
  projectIcon?: string | null;
  handlers: RowHandlers;
}) {
  const t = useTranslation();
  const info = row.info;
  const count = info?.attachments ?? 0;
  const preview = info?.preview.trim() || (count ? `${count} ${count === 1 ? "attachment" : "attachments"}` : "");
  const label = preview || row.title;
  return (
    <div className="sb-item">
      <div
        role="button"
        tabIndex={0}
        data-session={row.id}
        data-section="drafts"
        data-testid="sidebar-draft-row"
        aria-current={current ? "true" : undefined}
        aria-pressed={picked}
        className="sb-row sb-card sb-draft"
        onClick={(event) => {
          event.preventDefault();
          event.stopPropagation();
          handlers.onClick(row.id, event);
        }}
        onContextMenu={(event) => {
          event.preventDefault();
          event.stopPropagation();
          handlers.onMenu(row.id, { x: event.clientX, y: event.clientY });
        }}
        onKeyDown={(event) => {
          if (event.target !== event.currentTarget) return;
          if (event.key === "Enter" || event.key === " ") {
            event.preventDefault();
            handlers.onClick(row.id, event);
          } else if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
            event.preventDefault();
            handlers.onMenu(row.id, event.currentTarget);
          }
        }}
      >
        {label !== row.title && <span className="sr-only">{row.title}</span>}
        <div className="sb-line">
          <span className="sb-glyph sb-pen" aria-hidden>
            <Icon name="pencil" className="size-3" />
          </span>
          <span className="sb-title">{label}</span>
          <span className="sb-slot" data-controls="true">
            <span className="sb-slot-label" />
            <span className="sb-controls">
              <button
                type="button"
                aria-label={t("Discard draft")}
                title={t("Discard draft")}
                className="sb-control"
                onClick={stopped(() => handlers.onDiscard(row.id))}
              >
                <Icon name="close" className="size-3" />
              </button>
            </span>
          </span>
        </div>
        <div className="sb-line sb-meta">
          <ProjectMark label={row.project_label} icon={projectIcon} scratch={row.monogram === null} />
          <span className="sb-project">{row.project_label}</span>
        </div>
      </div>
    </div>
  );
}

function Chevron({ expanded }: { expanded: boolean }) {
  return <Icon name="chevron-down" className={cn("sb-chevron", !expanded && "sb-chevron-folded")} />;
}

/** Rolls in from the side it moved to. Plain text at rest: the digits of `Rolled` sit half a pixel off the sidebar's. */
export function Count({
  value,
  children = value,
  className = "sb-count",
}: {
  value: number;
  children?: ReactNode;
  className?: string;
}) {
  const text = useRef<HTMLSpanElement>(null);
  const shown = useRef(value);
  useLayoutEffect(() => {
    if (shown.current === value) return;
    const from = value > shown.current ? "0 0.6em" : "0 -0.6em";
    shown.current = value;
    play(text.current!, [{ translate: from, opacity: 0, offset: 0 }], { duration: ms.spring, ease: ease.spring });
  }, [value]);
  return (
    <span ref={text} className={className}>
      {children}
    </span>
  );
}

function Urgency({ status }: { status: Status }) {
  const t = useTranslation();
  return (
    <span className="sb-urgency">
      <StatusGlyph status={status} />
      <span className="sr-only">{t(STATUS_LABELS[status])}</span>
    </span>
  );
}

/** Working, Snoozed or Settled: its label, a rule, its count and the fold (T3's `SidebarSectionHeader`). */
export function ShelfHeader({
  shelf,
  label,
  count,
  expanded,
  target,
  onToggle,
}: {
  shelf: string;
  label: string;
  count: number;
  expanded: boolean;
  target?: boolean;
  onToggle: () => void;
}) {
  return (
    <button
      type="button"
      aria-expanded={expanded}
      data-testid={`sidebar-${shelf}-shelf-toggle`}
      data-drop={target ? "true" : undefined}
      className="sb-shelf"
      onClick={onToggle}
    >
      <span className="sb-shelf-label">{label}</span>
      <Count value={count} />
      <Chevron expanded={expanded} />
    </button>
  );
}

/** A project's folder in the boring sidebar and in Group by project (T3's `SidebarProjectFolderHeader`). */
export function FolderHeader(props: {
  draggable?: boolean;
  project: string;
  label: string;
  icon: string | null;
  monogram: string | null;
  pinned: boolean;
  hidden: boolean;
  collapsed: boolean;
  count: number;
  urgency: Status | null;
  target?: boolean;
  /** The figures of a folded project's bots. */
  bots?: ReactNode;
  onToggle: () => void;
  onMenu: (anchor: MenuAnchor) => void;
  onNewThread: () => void;
}) {
  const t = useTranslation();
  return (
    <div
      className="sb-folder"
      draggable={props.draggable}
      data-project={props.project}
      data-drop={props.target ? "true" : undefined}
    >
      <button
        type="button"
        aria-expanded={!props.collapsed}
        className="sb-folder-toggle"
        onClick={props.onToggle}
        onContextMenu={(event) => {
          event.preventDefault();
          props.onMenu({ x: event.clientX, y: event.clientY });
        }}
        onKeyDown={(event) => {
          if (event.key === "ContextMenu" || (event.shiftKey && event.key === "F10")) {
            event.preventDefault();
            props.onMenu(event.currentTarget);
          }
        }}
      >
        <ProjectMark label={props.label} icon={props.icon} scratch={props.monogram === null} />
        {/* Named by what it shows, so the folded folder's status is heard too; an aria-label would hide it. */}
        <span className="sb-folder-name">{props.label}</span>
        <span className="sr-only"> {t("project")}</span>
        {props.pinned && (
          <span role="img" aria-label={t("Pinned")} className="sb-folder-pin">
            <Icon name="pin" className="size-3" />
          </span>
        )}
        {props.hidden && (
          <span role="img" aria-label={t("Hidden")} className="sb-folder-pin">
            <Icon name="eye-off" className="size-3" />
          </span>
        )}
        {props.collapsed && props.urgency ? (
          <Urgency status={props.urgency} />
        ) : (
          props.count > 0 && <span className="sb-count" data-count={props.count} />
        )}
        {props.collapsed && props.bots}
        <Chevron expanded={!props.collapsed} />
      </button>
      <button
        type="button"
        aria-label={t("New thread in {project}", { project: props.label })}
        title={t("New thread in {project}", { project: props.label })}
        className="sb-folder-new"
        onClick={props.onNewThread}
      >
        <Icon name="plus" className="size-3.5" />
      </button>
    </div>
  );
}

/** A thread group's heading: icon, name, the count or a folded group's most urgent status (BAR-58, BAR-59). */
export function GroupHeader(props: {
  group: ThreadGroup;
  count: number;
  urgency: Status | null;
  tint: boolean;
  /** Rows follow under the heading. */
  open?: boolean;
  target?: boolean;
  /** In Pinned and Active a drag of the heading moves the group with its members (BAR-60). */
  draggable?: boolean;
  onToggle: () => void;
  onMenu: (anchor: MenuAnchor) => void;
}) {
  const t = useTranslation();
  const { group } = props;
  return (
    <div
      className="sb-group"
      data-group={group.id}
      data-color={group.color ?? undefined}
      data-tint={props.tint && group.color ? "true" : undefined}
      data-open={props.open ? "true" : undefined}
      data-drop={props.target ? "true" : undefined}
      style={customColor(group.color)}
      draggable={props.draggable}
    >
      <button
        type="button"
        aria-expanded={!group.collapsed}
        className="sb-group-toggle"
        onClick={props.onToggle}
        onContextMenu={(event) => {
          event.preventDefault();
          props.onMenu({ x: event.clientX, y: event.clientY });
        }}
      >
        <Chevron expanded={!group.collapsed} />
        <GroupMark icon={group.icon} color={group.color} />
        <span className="sb-group-name">{group.name}</span>
        {group.collapsed && props.urgency ? <Urgency status={props.urgency} /> : <Count value={props.count} />}
      </button>
      <button
        type="button"
        aria-label={t("Group actions for {name}", { name: group.name })}
        title={t("Group actions for {name}", { name: group.name })}
        className="sb-group-actions"
        onClick={(event) => props.onMenu(event.currentTarget)}
      >
        <Icon name="ellipsis" className="size-3.5" />
      </button>
    </div>
  );
}

/** A section that does not fold: Pinned, Needs you or Idle. */
export function Boundary({ label, count, target }: { label: string; count: number; target: boolean }) {
  return (
    <div className="sb-boundary" data-drop={target ? "true" : undefined}>
      <span>{label}</span>
      {count > 0 && <Count value={count} />}
    </div>
  );
}

export function MoreButton({ label, onClick }: { label: string; onClick: () => void }) {
  return (
    <button type="button" className="sb-more" onClick={onClick}>
      {label}
    </button>
  );
}
