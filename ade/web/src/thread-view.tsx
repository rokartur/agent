import { ContextMenuPanel, ContextMenuRoot, useContextMenu, type ContextMenuItem } from "@rokartur/ui/context-menu";
import { completeMarkdown } from "@rokartur/ui/markdown";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { useSmoothText } from "@rokartur/ui/streaming";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import { cn } from "cn";
import type { RecordedDiff as Diff } from "./diff-request";
import {
  lazy,
  memo,
  Suspense,
  useCallback,
  useEffect,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type Ref,
} from "react";
import { backgroundUpdates } from "./background-updates";
import { useBrowserPreferences } from "./browser-prefs";
import { useQueue } from "./composer-queue-store";
import { promptLinkFor } from "./desktop-prompt-link";
import { FeedbackRequestCard } from "./diagnostics-feedback";
import { useFeedbackRequests, type FeedbackRequest } from "./diagnostics-ipc";
import { FEEDBACK_TRACKER_URL } from "./diagnostics-model";
import { FindBar } from "./find-bar";
import { Icon } from "./icon";
import { useLocale, useTranslation } from "./internationalization";
import { Button } from "@rokartur/ui/button";
import { LinkRequestCard } from "./link-request-card";
import { MediaImage } from "./media-view";
import { Clock, RowActions } from "./message-actions";
import { CopyButton, MessageButton, messageButton } from "./message-button";
import { still } from "./motion";
import { createThreadScroll } from "./page-scroll";
import { hasCard, PendingRequest, type Answering } from "./pending-request";
import { useReadingPosition } from "./read-aloud-tracking";
import { readAloud } from "./read-aloud";
import { ReadAloudButton } from "./read-aloud-bar";
import { metaPlaces, wasInterrupted } from "./reply-meta";
import { Rolled } from "./rolled";
import { findMatches, openRequest, type Row, type Thread } from "./thread";
import { upcoming } from "./thread-usage-model";
import { clickTarget, linkKind, linkMenu, webUrl } from "./transcript-links";
import { TranscriptMarkdown, type MarkdownOptions } from "./transcript-markdown";
import {
  activeAgents,
  bareHead,
  CITATION_MAX,
  citationOf,
  feedbackPlaces,
  finalReplies,
  FOLD_FINISHED_TURNS,
  forkTurns,
  isCompacting,
  isCurrent,
  openingRow,
  pinMode,
  promptsBefore,
  retryOf,
  runningFrom,
  shownRows,
  sourceOf,
  splitBlocks,
  stepTurn,
  TRANSCRIPT_DEFAULTS,
  turnStarts,
  visibleText,
  type Citation,
  type ForkRequest,
  type StreamingMode,
  type TranscriptSettings,
} from "./transcript-model";
import { useRowMotion } from "./transcript-motion";
import {
  expandFormulaEdges,
  pickSelection,
  SelectionToolbar,
  selectionText,
  type Picked,
} from "./transcript-selection";
import { SentAttachments } from "./sent-attachments";
import { transcriptPreferences, useDevicePreferences } from "./settings-store";
import { TurnRail } from "./turn-rail";
import { UserMessage } from "./user-message";
import { ThinkingRow, WorkGroup } from "./work-log";
import {
  DividerRow,
  FoldedMessage,
  foldedMessage,
  followUpSender,
  GateRow,
  NoteRow,
  PermissionRow,
  QuestionRow,
  TasksRow,
  TriggerRow,
  TurnHead,
} from "./work-log-rows";
import { SubagentRows } from "./work-log-subagents";

export type { Citation, ForkRequest, TranscriptSettings } from "./transcript-model";

/** From the end, within which the list keeps following new output. */
const FOLLOW_SLACK = 32;
/** T3 Code's CHAT_TIMELINE_ANCHOR_OFFSET: a prompt just sent stays this far below the top while its turn runs. */
const ANCHOR_OFFSET = 24;
/** The space over the first row and under the last, as T3 Code's list header and footer leave. */
const LIST_START = 24;
const LIST_END = 16;
/** The rows of a running turn that make T3 Code let go of its prompt and follow the end again: tool activity. */
const WORK = new Set<Row["kind"]>(["tools", "subagent", "permission", "question", "html"]);
/** The chat column, `--chat-content-max-width` in T3 Code, and its padding from `sm` on and under it. */
const LANE = 736;
const mac = navigator.userAgent.includes("Mac");

const VisualReply = lazy(() => import("./visual-reply"));
const McpAppFrame = lazy(async () => ({ default: (await import("./mcp-app-frame")).McpAppFrame }));

/** What the window's commands call on the thread shown: `chat.find`, `thread.previousTurn`, `thread.nextTurn`,
 * `chat.citeSelection`, and a citation chip's way back to its source. */
export type ThreadViewHandle = {
  /** Opens the find bar, on the first match of `query` when it is given. */
  find(query?: string): void;
  toggleDetails(): void;
  scrollThread(
    action: "thread::ScrollUp" | "thread::ScrollDown" | "thread::ScrollToTop" | "thread::ScrollToBottom",
  ): void;
  scrollPage(direction: -1 | 1): void;
  toEnd(): void;
  previousTurn(): void;
  nextTurn(): void;
  /** Cites the selection in a reply; false when there is none to cite. */
  citeSelection(): boolean;
  /** Scrolls row `id` into view and marks it; false when the thread does not show it. */
  reveal(id: number): boolean;
};

type Props = {
  commandText?: { command: string; text: string };
  allowLocalImages?: boolean;
  openBrowser?: (url: string) => void;
  session: string;
  cwd?: string;
  rows: Row[];
  /** The session is streaming: its last text row reveals at a steady pace. */
  live: boolean;
  onLink: (url: string, modified?: boolean) => void;
  /** "Edit as a new prompt"; without it prompts offer no edit. */
  onEditPrompt?: (text: string) => void;
  /** "Rewind to here" on the `nth` current prompt; without it prompts offer no rewind. */
  onRewind?: (nth: number, prompt: string) => void;
  ref?: Ref<ThreadViewHandle>;
  settings?: TranscriptSettings;
  hostPreferences?: Thread["transcript"];
  /** "Fork from this response" and, in "More actions", "Fork from here with a summary". */
  onFork?: (fork: ForkRequest) => void;
  /** The agent can summarize the history a fork takes: only then does "More actions" offer "Fork from here with a
   * summary". */
  canSummarizeFork?: boolean;
  /** Cite in the selection bar; false when the composer took no citation, which keeps the selection. */
  onCite?: (citation: Citation, cited: Range) => boolean | void;
  /** "Ask in side chat" in the selection bar: a side chat with the quote in its draft, sent by nobody. */
  onAskInSideChat?: (citation: Citation) => void;
  /** "Reply to this response": the reply quoted in the composer. */
  onReply?: (citation: Citation) => void;
  /** "Retry" on the error that ended the last turn: its prompt, sent again, and that prompt's `nth`. */
  onRetry?: (prompt: string, nth: number, attachments: string[]) => void;
  /** "Open diff" on a file a call changed. */
  openSubagent?: (session: string, call: string) => void;
  /** Who serves the current model, whose mark a subagent's row has. */
  provider?: string;
  onOpenDiff?: (path: string, change: Diff) => void;
  /** The session's stored records are read. Rows empty then are a new thread's, whose first prompt is held at the top
   * as any later one; rows empty before are only not read yet, and the history that comes holds nothing. */
  loaded?: boolean;
  /** Only the last turns are in `rows` so far. */
  partial?: boolean;
  /** `Thread.replayedTo`: a prompt under it is one of the history, not one just sent. */
  replayedTo?: number;
  /** Answers the open request at its row. Without it the row only says that the agent waits. */
  answering?: Answering;
  /** Under the last row, in the chat column: what goes on now and the messages that wait. */
  footer?: ReactNode;
  /** "Run in terminal" on a command in a code block. */
  onRunCommand?: (command: string) => void;
};

/** A session's transcript: a virtualized list that follows new output while it is scrolled to the end. */
export function ThreadView(props: Props) {
  const t = useTranslation();
  const {
    session,
    openBrowser,
    rows,
    live,
    onLink,
    onRewind,
    onEditPrompt,
    ref,
    loaded = false,
    partial = false,
    replayedTo = 0,
  } = props;
  const device = useDevicePreferences();
  const settings = { ...transcriptPreferences(device), ...props.settings };
  const { onFork, canSummarizeFork = false, onCite, onAskInSideChat, onReply, onRetry, onOpenDiff } = props;
  const toolCalls = settings.toolCalls ?? TRANSCRIPT_DEFAULTS.toolCalls;
  const wordWrap = settings.wordWrap ?? TRANSCRIPT_DEFAULTS.wordWrap;
  const math = settings.math ?? TRANSCRIPT_DEFAULTS.math;
  const runCommand = useRef(props.onRunCommand);
  runCommand.current = props.onRunCommand;
  const canRun = props.onRunCommand !== undefined;
  const markdown = useMemo<MarkdownOptions>(
    () => ({ wordWrap, math, onRunCommand: canRun ? (command) => runCommand.current?.(command) : undefined }),
    [wordWrap, math, canRun],
  );
  const scroller = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const scrolledTo = useRef(0);
  // The user's last wheel or key turned up. A slow scroll up stands still between its steps, still near the end.
  const turnedUp = useRef(false);
  const [behind, setBehind] = useState(false);
  const [scrolled, setScrolled] = useState(false);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [override, setOverride] = useState<boolean>();
  const expanded = override ?? props.hostPreferences?.expand_tools ?? false;
  const showThinking = expanded && (props.hostPreferences?.expand_thinking ?? true);
  const expandedByDefault = (row: Row) =>
    row.kind === "tools" || followUpSender(row) ? expanded : row.kind === "thought" && showThinking;
  // A line-mode wheel carries detents. Retain the native resolution and inertia of pixel-mode trackpads.
  const lines = props.hostPreferences?.scroll_lines;
  useEffect(() => {
    const element = scroller.current;
    if (!element || !lines) return;
    const wheel = (event: WheelEvent) => {
      if (
        event.deltaMode !== WheelEvent.DOM_DELTA_LINE ||
        !event.deltaY ||
        event.ctrlKey ||
        event.shiftKey ||
        event.defaultPrevented ||
        !event.cancelable
      )
        return;
      for (let node = event.target as HTMLElement | null; node && node !== element; node = node.parentElement) {
        if (node.scrollHeight > node.clientHeight && /^(auto|scroll)$/.test(getComputedStyle(node).overflowY)) return;
      }
      event.preventDefault();
      const style = getComputedStyle(element);
      const line = parseFloat(style.lineHeight) || parseFloat(style.fontSize) * 1.2;
      element.scrollTop += event.deltaY * lines * line;
    };
    element.addEventListener("wheel", wheel, { passive: false });
    return () => element.removeEventListener("wheel", wheel);
  }, [lines]);
  const [find, setFind] = useState<{ query: string; at: number } | null>(null);
  const findInput = useRef<HTMLInputElement>(null);
  // T3 Code's anchoring: a prompt just sent is held ANCHOR_OFFSET below the top, with room under its reply to grow
  // into, until its turn's first tool activity hands the view back to the end. A scroll of the user's lets go of it.
  const [anchor, setAnchor] = useState<{ id: number; held: boolean } | null>(null);
  const anchored = useRef(anchor);
  anchored.current = anchor;
  /** The view's top while a prompt is held: set by each render, and cleared at once when the prompt is let go. */
  const heldTop = useRef<number | null>(null);
  const [scroll] = useState(() => createThreadScroll(() => scroller.current));
  useEffect(() => {
    window.addEventListener("keyup", scroll.release);
    window.addEventListener("blur", scroll.release);
    return () => {
      window.removeEventListener("keyup", scroll.release);
      window.removeEventListener("blur", scroll.release);
      scroll.stop();
    };
  }, [scroll]);
  const letGo = () => {
    // A way to the end that is stopped ends there: the follow would jump the rest of it.
    if (scroll.stop()) following.current = false;
    const current = anchored.current;
    if (!current?.held) return;
    // Before the next render: the scroll of the gesture that lets go is read first, and it alone shows the pill; a
    // pin a frame already asked for would take that scroll back.
    anchored.current = { ...current, held: false };
    heldTop.current = null;
    setAnchor(anchored.current);
  };
  // The thread's size, and its top in the window, where the minimap centres as T3 Code's does under its composer.
  const [viewport, setViewport] = useState({ width: 0, height: 0, top: 0 });
  useEffect(() => {
    const element = scroller.current;
    if (!element) return;
    const observer = new ResizeObserver(([entry]) => {
      const width = Math.round(entry.contentRect.width);
      const height = Math.round(entry.contentRect.height);
      const top = Math.round(element.getBoundingClientRect().top);
      setViewport((size) =>
        size.width === width && size.height === height && size.top === top ? size : { width, height, top },
      );
    });
    observer.observe(element);
    return () => observer.disconnect();
  }, []);

  // CHAT-45: the running turn keeps the streaming mode it started with.
  const last = rows[rows.length - 1];
  const turn = last?.kind === "footer" && last.ended === null ? last.id : null;
  const pin = useRef({ turn: null as number | null, mode: settings.streaming ?? TRANSCRIPT_DEFAULTS.streaming });
  pin.current = pinMode(pin.current, turn, settings.streaming ?? TRANSCRIPT_DEFAULTS.streaming);
  const streamingMode = pin.current.mode;

  // A finished turn's head folds its work; T3 Code folds none in zen.
  const [flipped, setFlipped] = useState<ReadonlySet<number>>(new Set());
  const folded = useMemo(() => {
    if (toolCalls === "zen") return new Set<number>();
    if (!FOLD_FINISHED_TURNS || expanded) return flipped;
    const ids = new Set<number>();
    const prompt = rows.findLastIndex((row) => row.kind === "user");
    for (const [ix, row] of rows.entries()) {
      if (row.kind !== "footer" || row.ended === null) continue;
      // A stopped turn stays open until the next one starts.
      const stopped = row.ended.reason === "cancelled" && ix > prompt;
      if (flipped.has(row.id) === stopped) ids.add(row.id);
    }
    return ids;
  }, [rows, flipped, toolCalls, expanded]);
  /** Before a press changes the heights of the rows: they glide to their new places. */
  const holdRows = useRef(() => {});
  const fold = useCallback((id: number) => {
    holdRows.current();
    following.current = false;
    setFlipped((flipped) => {
      const next = new Set(flipped);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }, []);

  const finding = find !== null;
  const asked = openRequest(rows);
  const running = useMemo(() => runningFrom(rows), [rows]);
  const foldUpdates = device.foldBackgroundUpdates && toolCalls !== "zen";
  const updates = useMemo(
    () => (foldUpdates ? backgroundUpdates(rows, running) : undefined),
    [rows, running, foldUpdates],
  );
  const shown = useMemo(
    () =>
      shownRows(rows, { toolCalls, streaming: streamingMode, finding, folded, asking: asked !== undefined, updates }),
    [rows, toolCalls, streamingMode, finding, folded, asked, updates],
  );
  const list = shown.rows;
  const compacting = useMemo(() => rows.slice(running).some(isCompacting), [rows, running]);
  const final = useMemo(() => updates?.final ?? finalReplies(rows, running), [rows, running, updates]);
  const replies = useMemo(() => metaPlaces(shown, final), [shown, final]);
  const matches = useMemo(() => (find ? findMatches(list, find.query) : []), [list, find?.query]);
  const current = find ? matches[find.at] : undefined;
  // Keep the text between both ends of a native drag in the DOM, even after it leaves the overscan.
  const [selectedRows, setSelectedRows] = useState<[number, number] | null>(null);
  const wasPartial = useRef(false);
  useEffect(() => {
    wasPartial.current = partial;
  }, [partial]);
  // The open request keeps its card, and what is typed in it, while the thread is scrolled away from it.
  const askedAt = asked ? list.indexOf(asked) : -1;
  const [footerHeight, setFooterHeight] = useState(0);
  const virtual = useVirtualizer({
    rangeExtractor: useCallback(
      (range: Parameters<typeof defaultRangeExtractor>[0]) => {
        const visible = defaultRangeExtractor(range);
        if (!selectedRows && askedAt < 0) return visible;
        const pinned = new Set(visible);
        if (askedAt >= 0 && askedAt < range.count) pinned.add(askedAt);
        const [first, last] = selectedRows ?? [0, -1];
        for (let i = first; i <= last && i < range.count; i++) pinned.add(i);
        return Array.from(pinned).sort((a, b) => a - b);
      },
      [selectedRows, askedAt],
    ),
    // The earlier turns come in above the rows on the screen, which stay where they are.
    anchorTo: wasPartial.current && !partial ? "end" : "start",
    count: list.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => 64,
    getItemKey: (ix) => list[ix].id,
    overscan: 6,
    paddingStart: LIST_START,
    paddingEnd: LIST_END + footerHeight,
  });
  const footer = useRef<HTMLDivElement>(null);
  const hasFooter = props.footer !== undefined;
  useLayoutEffect(() => {
    const element = footer.current;
    if (!element) return setFooterHeight(0);
    const measure = () => setFooterHeight(element.offsetHeight);
    measure();
    const observer = new ResizeObserver(measure);
    observer.observe(element);
    return () => observer.disconnect();
  }, [hasFooter]);
  // Mechanic 10: a row opened or closed keeps its trigger where it was, so the follow stops; it resumes at the end.
  const toggle = useCallback((key: string) => {
    holdRows.current();
    following.current = false;
    setOpen((open) => {
      const next = new Set(open);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  }, []);
  holdRows.current = useRowMotion({ session, list, virtual, footer, loaded, replayedTo, asked: asked?.id }).hold;
  const streamed = live ? streamedReply(rows, list, running) : -1;

  // CHAT-55: with `openAtLastPrompt` the thread opens with its last prompt at the top, and stays there.
  const opened = useRef(false);
  useLayoutEffect(() => {
    if (opened.current || list.length === 0) return;
    opened.current = true;
    if (!(settings.openAtLastPrompt ?? TRANSCRIPT_DEFAULTS.openAtLastPrompt)) return;
    const at = openingRow(list);
    if (at === null) return;
    following.current = false;
    virtual.scrollToIndex(at, { align: "start" });
  }, [list.length]);

  // A prompt newer than the last one seen is held at the top; not on opening, nor after a rewind or a reload, which
  // bring back an older one. A new thread's first prompt is newer than none.
  const prompt = useMemo(() => rows.findLast((row) => row.kind === "user")?.id ?? null, [rows]);
  const seenPrompt = useRef<{ session: string; id: number | null } | null>(null);
  useLayoutEffect(() => {
    if (rows.length === 0 && !loaded) return;
    const before = seenPrompt.current;
    seenPrompt.current = { session, id: prompt };
    // Another session's rows: its prompt is not one just sent, and the last session's anchor is not its.
    if (before !== null && before.session !== session) setAnchor(null);
    if (before?.session !== session || prompt === null || (before.id !== null && prompt <= before.id)) return;
    // A replay opens the thread anew: at its end, or at its last prompt.
    const held = prompt >= replayedTo || (settings.openAtLastPrompt ?? TRANSCRIPT_DEFAULTS.openAtLastPrompt);
    following.current = !held;
    setBehind(false);
    setAnchor(held ? { id: prompt, held } : null);
  }, [session, prompt, rows.length === 0, loaded]);
  useLayoutEffect(() => {
    if (anchor === null) return;
    const at = rows.findIndex((row) => row.id === anchor.id);
    if (at < 0) {
      setAnchor(null);
      return;
    }
    for (let ix = Math.max(at + 1, running); ix < rows.length; ix++)
      if (WORK.has(rows[ix].kind)) {
        following.current = anchor.held;
        setAnchor(null);
        return;
      }
  }, [rows, running, anchor]);
  // The room under the held prompt's turn: enough for the prompt to reach its place at the top.
  const anchorAt = anchor === null ? -1 : list.findIndex((row) => row.id === anchor.id);
  const anchorStart = anchorAt < 0 ? undefined : virtual.measurementsCache[anchorAt]?.start;
  const total = virtual.getTotalSize();
  const room = anchorStart === undefined ? 0 : Math.max(0, anchorStart - ANCHOR_OFFSET + viewport.height - total);
  const roomRef = useRef(room);
  roomRef.current = room;
  heldTop.current = anchor?.held && anchorStart !== undefined ? Math.max(0, anchorStart - ANCHOR_OFFSET) : null;

  // At the next frame, not in the commit: a read of scrollHeight after each commit forced a layout per view per
  // commit, 11% of the main thread with 8 sessions streaming. In one frame's callbacks only the first read lays out.
  const pinning = useRef(0);
  useLayoutEffect(() => {
    if ((!following.current && heldTop.current === null) || pinning.current) return;
    pinning.current = requestAnimationFrame(() => {
      pinning.current = 0;
      const element = scroller.current;
      if (!element || scroll.goesToEnd()) return;
      if (heldTop.current !== null) element.scrollTop = heldTop.current;
      else if (following.current) element.scrollTop = element.scrollHeight;
    });
  });
  useEffect(
    () => () => {
      cancelAnimationFrame(pinning.current);
      // StrictMode mounts twice: a stale id would stop every later pin.
      pinning.current = 0;
    },
    [],
  );

  // The match shown: its row opens, so the match is drawn, and comes into view.
  useEffect(() => {
    if (!current) return;
    following.current = false;
    letGo();
    const row = list[current.row];
    const key = String(row.id);
    setOpen((open) => {
      const next = new Set(open);
      if (expandedByDefault(row)) next.delete(key);
      else next.add(key);
      return next;
    });
    virtual.scrollToIndex(current.row, { align: "center" });
    // Only a step to another match scrolls, not a streamed row.
  }, [current?.row, current?.nth]);

  // Painted after every render: the rows on screen change with each scroll and each streamed chunk.
  useEffect(() => {
    if (!find) return;
    paintMatches(scroller.current!, find.query, current);
  });
  useEffect(() => {
    if (!finding) return;
    return () => {
      CSS.highlights.delete("find");
      CSS.highlights.delete("find-current");
    };
  }, [finding]);

  const openFind = (query?: string) => {
    setFind((find) => (query ? { query, at: 0 } : (find ?? { query: "", at: 0 })));
    requestAnimationFrame(() => findInput.current?.select());
  };
  const closeFind = () => {
    setFind(null);
    scroller.current!.focus();
  };
  const stepFind = (by: number) => {
    if (!find || matches.length === 0) return;
    const at = (find.at + by + matches.length) % matches.length;
    setFind({ ...find, at });
    if (matches[at].row !== current?.row) mark(list[matches[at].row].id);
  };
  const releaseEnd = () => {
    following.current = false;
    letGo();
  };
  const showRow = (ix: number) => {
    releaseEnd();
    virtual.scrollToIndex(ix, { align: "start" });
  };
  const jumpTo = (ix: number) => {
    showRow(ix);
    mark(list[ix].id);
  };
  useReadingPosition(session, scroller, list, showRow, releaseEnd);
  const toEnd = (seen = false) => {
    scroll.stop();
    following.current = true;
    setBehind(false);
    if (anchored.current) setAnchor(null);
    if (seen) scroll.end();
    // Without the room under a held prompt the end is where the next frame pins it.
    else if (!anchored.current) scroller.current!.scrollTop = scroller.current!.scrollHeight;
  };

  const follow = () => {
    following.current = true;
    if (anchored.current) setAnchor(null);
  };

  // CHAT-60: the turns, and the row at the top of the view they step from.
  const starts = useMemo(() => turnStarts(list), [list]);
  const top = virtual.range?.startIndex ?? 0;
  const bottom = virtual.range?.endIndex ?? top;
  const stepTo = (by: 1 | -1) => {
    const target = stepTurn(starts, top, by);
    if (target !== null) jumpTo(target);
  };

  // The row a jump leads to, marked for a moment: a citation's source, a turn of the rail, a match.
  const [flash, setFlash] = useState<{ id: number } | null>(null);
  const mark = (id: number) => setFlash({ id });
  useEffect(() => {
    if (flash === null) return;
    const timer = setTimeout(() => setFlash(null), still() ? 1600 : 700);
    return () => clearTimeout(timer);
  }, [flash]);

  // CHAT-65..67: the selection in one reply, and its bar.
  const [picked, setPicked] = useState<Picked | null>(null);
  const toolbar = useRef<HTMLDivElement | null>(null);
  const pressing = useRef(false);
  const dismissedSelection = useRef<string | null>(null);
  const reselect = useRef(() => {});
  useEffect(() => {
    let frame = 0;
    const selectedIndex = (node: Node | null) => {
      if (!node || !scroller.current?.contains(node)) return undefined;
      const index = (node instanceof Element ? node : node.parentElement)?.closest<HTMLElement>(
        "[data-index][data-row]",
      )?.dataset.index;
      return index === undefined ? undefined : Number(index);
    };
    const update = () => {
      const selection = document.getSelection();
      const start = selection && !selection.isCollapsed ? selectedIndex(selection.anchorNode) : undefined;
      const end = selection && !selection.isCollapsed ? selectedIndex(selection.focusNode) : undefined;
      setSelectedRows((previous) => {
        if (start === undefined || end === undefined) return null;
        const first = Math.min(start, end),
          last = Math.max(start, end);
        return previous?.[0] === first && previous[1] === last ? previous : [first, last];
      });
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const element = scroller.current;
        const next = element && !pressing.current ? pickSelection(element) : null;
        setPicked(next && next.text !== dismissedSelection.current ? next : null);
      });
    };
    const release = (event: PointerEvent) => {
      if (!pressing.current) return;
      pressing.current = false;
      update();
      const selection = document.getSelection();
      if (
        props.hostPreferences?.copy_on_select &&
        event.type === "pointerup" &&
        event.isTrusted &&
        event.button === 0 &&
        selection?.rangeCount &&
        !selection.isCollapsed &&
        scroller.current?.contains(selection.anchorNode) &&
        scroller.current.contains(selection.focusNode)
      ) {
        const text = selectionText(expandFormulaEdges(selection.getRangeAt(0)).cloneContents());
        if (text.trim()) void navigator.clipboard?.writeText(text).catch(() => {});
      }
    };
    const clearOutside = (event: PointerEvent) => {
      const selection = document.getSelection();
      if (
        event.button !== 0 ||
        !(event.target instanceof Node) ||
        scroller.current?.contains(event.target) ||
        toolbar.current?.contains(event.target)
      )
        return;
      if (selection?.anchorNode && !selection.isCollapsed && scroller.current?.contains(selection.anchorNode))
        selection.removeAllRanges();
    };
    document.addEventListener("pointerdown", clearOutside, true);
    document.addEventListener("pointercancel", release);
    reselect.current = update;
    document.addEventListener("selectionchange", update);
    document.addEventListener("pointerup", release);
    return () => {
      cancelAnimationFrame(frame);
      document.removeEventListener("pointerdown", clearOutside, true);
      document.removeEventListener("pointercancel", release);
      document.removeEventListener("selectionchange", update);
      document.removeEventListener("pointerup", release);
    };
  }, [props.hostPreferences?.copy_on_select]);
  const pickedAt = picked && picked.index < list.length ? sourceOf(shown, picked.index) : -1;
  const pickedRow = pickedAt >= 0 ? rows[pickedAt] : undefined;
  const quote = (text: string) => citationOf(session, rows, pickedAt, text);
  const citable = pickedRow !== undefined && isCurrent(pickedRow);
  const cite = () => {
    if (!picked || !onCite || !citable || picked.text.length > CITATION_MAX) return false;
    if (onCite(quote(picked.text), picked.range) === false) return false;
    document.getSelection()?.removeAllRanges();
    setPicked(null);
    return true;
  };

  const revealing = useRef<number | null>(null);
  const reveal = (id: number) => {
    const ix = list.findIndex((row) => row.id === id);
    const head = ix < 0 ? updates?.folded.get(rows.findIndex((row) => row.id === id)) : undefined;
    if (head !== undefined && folded.has(head)) {
      revealing.current = id;
      fold(head);
      return true;
    }
    if (ix < 0) return false;
    following.current = false;
    letGo();
    virtual.scrollToIndex(ix, { align: "center" });
    mark(id);
    return true;
  };
  useLayoutEffect(() => {
    const id = revealing.current;
    revealing.current = null;
    if (id !== null) reveal(id);
  }, [list]);

  const api = useRef<ThreadViewHandle>(null!);
  api.current = {
    find: openFind,
    toggleDetails() {
      holdRows.current();
      setOverride(!expanded);
      setFlipped(new Set());
      const ids = new Set(
        rows
          .filter((row) => row.kind === "tools" || row.kind === "thought" || followUpSender(row))
          .map((row) => String(row.id)),
      );
      setOpen((keys) => new Set([...keys].filter((key) => !ids.has(key.split(":")[0]))));
    },
    toEnd,
    scrollThread(action) {
      const element = scroller.current;
      if (!element || !list.length) return;
      if (action === "thread::ScrollToBottom") return toEnd();
      following.current = false;
      letGo();
      if (action === "thread::ScrollToTop") {
        element.scrollTop = 0;
        return;
      }
      const line = parseFloat(getComputedStyle(element).lineHeight) || 20;
      element.scrollTop += action === "thread::ScrollUp" ? -line : line;
    },
    scrollPage(direction) {
      const element = scroller.current;
      if (!element) return;
      if (anchored.current?.held || scroll.goesToEnd()) letGo();
      // At the end already no scroll comes that would follow it again.
      if (direction > 0 && element.scrollTop + element.clientHeight >= element.scrollHeight - 1) return toEnd();
      turnedUp.current = direction < 0;
      following.current = false;
      scroll.page(direction);
    },
    previousTurn: () => stepTo(-1),
    nextTurn: () => stepTo(1),
    citeSelection: cite,
    reveal,
  };
  useImperativeHandle(
    ref,
    () => ({
      find: (query) => api.current.find(query),
      toggleDetails: () => api.current.toggleDetails(),
      toEnd: () => api.current.toEnd(),
      scrollThread: (action) => api.current.scrollThread(action),
      scrollPage: (direction) => api.current.scrollPage(direction),
      previousTurn: () => api.current.previousTurn(),
      nextTurn: () => api.current.nextTurn(),
      citeSelection: () => api.current.citeSelection(),
      reveal: (id) => api.current.reveal(id),
    }),
    [],
  );

  // Rows render from memo: the callbacks they take read the latest props through one stable object.
  const latest = useRef({ onOpenDiff });
  latest.current = { onOpenDiff };
  const openDiff = useMemo(
    () => (onOpenDiff ? (path: string, change: Diff) => latest.current.onOpenDiff?.(path, change) : undefined),
    [Boolean(onOpenDiff)],
  );

  const { openLinksIn } = useBrowserPreferences();
  // Links stay in the app's window: the page hands each one to `onLink`, never a script or data link.
  const click = (event: React.MouseEvent) => {
    // The right button is an aux click too; it opens the link's menu.
    if (event.button > 1) return;
    const link = (event.target as HTMLElement).closest("a[href]");
    if (!link) return;
    event.preventDefault();
    const target = clickTarget(link.getAttribute("href")!);
    if (target === null) return;
    const modified = event.metaKey || event.ctrlKey;
    if (openLinksIn === "builtin" && !modified && openBrowser && linkKind(target) === "web") return openBrowser(target);
    onLink(target, modified);
  };
  // CHAT-50: the menu of the web link last right-clicked.
  const [menuLink, setMenuLink] = useState<{ href: string; image: boolean } | null>(null);
  const menuHref = menuLink?.href;
  const linkItems: ContextMenuItem[] = menuHref
    ? linkMenu(menuHref, openBrowser !== undefined).map(({ action, label }) => ({
        id: menuLink?.image && action === "copy-link" ? "copy-url" : action,
        label: menuLink?.image && action === "copy-link" ? t("Copy URL") : t(label),
        onSelect: () => {
          const url = webUrl(menuHref);
          if (action === "open-in-browser") openBrowser?.(url);
          else if (action === "open-external") onLink(url);
          else void navigator.clipboard.writeText(url);
        },
      }))
    : [];

  // The agent's reports about Agent, each a row of the turn it was filed in, as T3 Code draws FeedbackRequestCard. They
  // sit outside every reply's `data-cite-source` and find skips them, so no quote, match or reading takes their text.
  const feedback = useFeedbackRequests(session);
  const cards = useMemo(() => feedbackPlaces(rows, shown, feedback.data ?? []), [rows, shown, feedback.data]);
  const openTracker = () => onLink(FEEDBACK_TRACKER_URL);
  const [queue] = useQueue(session);
  const queued = queue.entries.length;
  const [beforeCount, afterCount] = t("{count} queued", { count: queued }).split(String(queued));
  const waitingBelow =
    asked?.kind === "permission" && asked.subagent
      ? t("Subagent waiting")
      : queued > 0 && (
          <>
            {beforeCount}
            <Rolled value={queued} />
            {afterCount}
          </>
        );
  // T3 Code's minimap shows in the margin left of the chat column, always once it is 48px wide.
  const pad = typeof window !== "undefined" && window.innerWidth >= 640 ? 48 : 12;
  const gutter = Math.max(0, (viewport.width - Math.min(LANE, viewport.width - 2 * pad)) / 2);

  return (
    <ContextMenuRoot label={t("Link actions")} items={linkItems}>
      <LinkMenuHost
        onLinkMenu={setMenuLink}
        onKeyDown={(event) => {
          if (event.key.toLowerCase() !== "f" || !(mac ? event.metaKey : event.ctrlKey) || event.shiftKey) return;
          event.preventDefault();
          openFind();
        }}
      >
        <div
          ref={scroller}
          role="log"
          data-thread-scroll=""
          aria-label={t("Thread")}
          // A log is live by itself: Orca read "Working for" every second and VoiceOver the whole thread each turn.
          aria-live="off"
          aria-busy={live}
          data-held={anchor?.held || undefined}
          data-finding={finding ? "" : undefined}
          // Focusable, so a click in the thread gives it the keys: the arrows scroll it and mod+f finds in it.
          tabIndex={0}
          className={cn("h-full overflow-y-auto", scrolled && "transcript-faded")}
          // Only the user stops the follow: the list moves its own scrollTop when a row above the view measures other
          // than its estimate, which on a slow machine left the follow off before the thread reached its end.
          onWheel={(event) => {
            letGo();
            if (event.deltaY) turnedUp.current = event.deltaY < 0;
            if (event.deltaY < 0) following.current = false;
          }}
          onTouchMove={() => {
            letGo();
            turnedUp.current = false;
            following.current = false;
          }}
          onKeyDown={(event) => {
            const page = event.target === event.currentTarget ? pageOf(event.nativeEvent) : 0;
            if (page) {
              event.preventDefault();
              api.current.scrollPage(page);
              return;
            }
            if (["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", " "].includes(event.key)) {
              letGo();
              turnedUp.current =
                ["ArrowUp", "PageUp", "Home"].includes(event.key) || (event.key === " " && event.shiftKey);
              if (turnedUp.current) following.current = false;
            }
            // T3 Code: Tab from a selection moves to its bar.
            if (event.key === "Tab" && !event.shiftKey && toolbar.current) {
              const first = toolbar.current.querySelector<HTMLButtonElement>("button:not(:disabled)");
              if (first) {
                event.preventDefault();
                first.focus();
              }
            }
          }}
          onPointerDown={(event) => {
            pressing.current = true;
            dismissedSelection.current = null;
            // A press on the scrollbar lands on the scroller itself.
            if (event.target === event.currentTarget) {
              letGo();
              turnedUp.current = false;
              following.current = false;
            }
          }}
          onScroll={(event) => {
            const element = event.currentTarget;
            // The end of the rows, above the room a held prompt keeps under them.
            const atEnd =
              element.scrollHeight - roomRef.current - element.scrollTop - element.clientHeight < FOLLOW_SLACK;
            const held = anchored.current?.held ?? false;
            // The first steps up are still within the slack. To follow again there would take the user back down.
            const up = turnedUp.current || element.scrollTop < scrolledTo.current;
            scrolledTo.current = element.scrollTop;
            setScrolled(element.scrollTop > 0);
            if (atEnd && !held && !up) follow();
            setBehind(!atEnd && !held && !scroll.goesToEnd());
            if (picked) reselect.current();
          }}

          // A formula copies as its TeX.
          onCopy={(event) => {
            const selection = document.getSelection();
            if (!selection?.rangeCount) return;
            const fragment = expandFormulaEdges(selection.getRangeAt(0)).cloneContents();
            if (!fragment.querySelector("[data-tex]")) return;
            event.preventDefault();
            event.clipboardData.setData("text/plain", selectionText(fragment));
          }}
          onClick={click}
          onAuxClick={click}
        >
          <div className="relative w-full" style={{ height: total + room }}>
            {virtual.getVirtualItems().map((item) => {
              const row = list[item.index];
              const at = sourceOf(shown, item.index);
              const actions = rowActions(row, at, replies.get(item.index));
              const filed = [
                ...(cards.after.get(item.index) ?? []),
                ...(item.index === list.length - 1 ? cards.end : []),
              ];
              return (
                <div
                  key={item.key}
                  data-index={item.index}
                  data-row={row.kind}
                  data-reading-id={session + "-" + row.id}
                  ref={virtual.measureElement}
                  className="absolute left-0 w-full px-3 sm:px-12"
                  // Not a transform: the header of a code block would stick by where the row lies without it.
                  style={{ top: item.start }}
                >
                  <div
                    className={cn(
                      "group relative mx-auto w-full rounded-control",
                      (row.kind !== "html" || row.app) && "max-w-[46rem]",
                      rowPad(row, list[item.index + 1], actions !== null),
                      flash?.id === row.id && (still() ? "bg-surface-muted" : "transcript-flash"),
                    )}
                  >
                    <RowView
                      allowLocalImages={props.allowLocalImages}
                      cwd={props.cwd}
                      session={session}
                      openBrowser={openBrowser}
                      row={row}
                      pending={(row.kind === "question" && row.answer === null && at >= running) || row === asked}
                      answering={row === asked ? props.answering : undefined}
                      now={row === shown.live}
                      streaming={item.index === streamed}
                      streamingMode={streamingMode}
                      markdown={markdown}
                      openKeys={keysOf(open, row.id)}
                      expanded={expandedByDefault(row)}
                      thoughts={showThinking}
                      current={at >= running}
                      asking={row.kind === "subagent" && asked?.kind === "permission" ? asked.subagent : undefined}
                      agents={row.kind === "footer" ? activeAgents(rows, at, running) : 0}
                      compacting={at >= running && compacting}
                      provider={props.provider}
                      inlineDiffs={device.diffsInChat && (props.hostPreferences?.inline_diffs ?? false)}
                      toggle={toggle}
                      folded={folded.has(row.id)}
                      onFold={toolCalls === "zen" || bareHead(rows, at, final, updates) ? undefined : fold}
                      openSubagent={props.openSubagent}
                      onOpenDiff={openDiff}
                      onRetry={retryFor(row, at)}
                    />
                    {actions}
                  </div>
                  {filed.length > 0 && <FeedbackCards cards={filed} session={session} onOpenTracker={openTracker} />}
                </div>
              );
            })}
            {hasFooter && (
              <div
                ref={footer}
                data-thread-footer=""
                data-find-ignore=""
                className="absolute left-0 w-full px-3 sm:px-12"
                style={{ top: total - LIST_END - footerHeight }}
              >
                <div className="mx-auto w-full max-w-[46rem]">{props.footer}</div>
              </div>
            )}
          </div>
          {props.commandText && (
            <details key={props.commandText.command} className="mx-auto max-w-[46rem] px-3 py-2 text-sm text-secondary">
              <summary className="cursor-pointer">
                * {props.commandText.command} · {t("Only in this tab")}
              </summary>
              <pre className="mt-2 max-h-60 overflow-auto font-mono text-xs leading-5 whitespace-pre-wrap select-text">
                {props.commandText.text}
              </pre>
            </details>
          )}
        </div>
        <TurnRail
          list={list}
          starts={starts}
          top={top}
          bottom={bottom}
          gutter={gutter}
          frame={{ top: -viewport.top, height: window.innerHeight }}
          onPick={jumpTo}
        />
        {find && (
          <FindBar
            label={t("Find in thread")}
            className="thread-find top-3 right-[calc(0.75rem-var(--chat-inset,0px))] w-[min(17.5rem,calc(100%-1.5rem))]"
            inputRef={findInput}
            query={find.query}
            matches={{ active: matches.length && find.at + 1, total: matches.length }}
            onQuery={(query) => setFind({ query, at: 0 })}
            onStep={stepFind}
            onClose={closeFind}
          />
        )}
        <button
          type="button"
          data-shown={behind && !anchor?.held && !finding ? "" : undefined}
          onClick={() => toEnd(true)}
          // The press leaves the text cursor in the composer.
          onPointerDown={(event) => event.preventDefault()}
          onMouseDown={(event) => event.preventDefault()}
          className="transcript-glass transcript-pill absolute bottom-1.5 left-1/2 flex h-6 cursor-pointer items-center gap-1 rounded-full border border-border/60 px-2 text-xs font-medium whitespace-nowrap text-foreground shadow-resting hover:border-border"
        >
          <Icon name="chevron-down" className="size-3.5" />
          {t("Scroll to end")}
          {waitingBelow && <span className="text-muted">· {waitingBelow}</span>}
        </button>
        {picked && pickedRow && (
          <SelectionToolbar
            picked={picked}
            toolbarRef={toolbar}
            actions={{
              onCite: onCite && citable ? () => void cite() : undefined,
              onAskInSideChat: onAskInSideChat && citable ? () => onAskInSideChat(quote(picked.text)) : undefined,
              onReadFrom: readAloud().available
                ? () => void readAloud().read(`${session}-${pickedRow.id}`, picked.rest, { plain: true })
                : undefined,
              onDismiss: () => {
                dismissedSelection.current = picked.text;
                setPicked(null);
                scroller.current?.focus();
              },
            }}
          />
        )}
      </LinkMenuHost>
      <ContextMenuPanel />
    </ContextMenuRoot>
  );

  /** CHAT-54: "Retry" on the error that ended the last turn, never on a row above a `/clear`. */
  function retryFor(row: Row, at: number) {
    if (row.kind !== "banner" || !onRetry) return undefined;
    const retry = retryOf(rows, at);
    return retry ? () => onRetry(retry.prompt, retry.nth, retry.attachments) : undefined;
  }

  /** Under a prompt its own actions; under the last row of a turn those of the turn's last reply. */
  function rowActions(row: Row, at: number, reply: number | undefined) {
    if (row.kind === "user") return promptActions(row, at);
    if (row.kind === "sent") return replyActions(row, at, false);
    const replied = reply === undefined ? undefined : rows[reply];
    return replied?.kind === "text" ? replyActions(replied, reply!, reply !== at) : null;
  }

  function promptActions(row: Extract<Row, { kind: "user" }>, at: number) {
    const current = isCurrent(row);
    const link = promptLinkFor(row.text);
    return (
      <RowActions side="end" at={row.at}>
        {current && onEditPrompt && (
          <MessageButton
            label={t("Edit from here")}
            icon="pencil"
            disabled={!onRewind}
            onClick={() => onRewind?.(promptsBefore(rows, at), row.text)}
          />
        )}
        {row.text.trim() && <CopyButton label={t("Copy message")} text={row.text} />}
        {link && <CopyButton label={t("Copy prompt link")} icon="link" text={link} />}
        {current && onEditPrompt && (
          <MoreActions side="end">
            <MenuItem onClick={() => onEditPrompt(row.text)}>{t("Edit as a new prompt")}</MenuItem>
          </MoreActions>
        )}
      </RowActions>
    );
  }

  /** The actions of the reply at `at`: copy on every one, the rest only on the model's current history. */
  function replyActions(row: Extract<Row, { kind: "text" | "sent" }>, at: number, always: boolean) {
    const turns = onFork ? forkTurns(rows, at) : null;
    return (
      <RowActions
        side="start"
        at={row.at}
        always={always}
        status={row.kind === "text" && wasInterrupted(rows, at) ? t("interrupted") : undefined}
      >
        {row.text.trim() && <CopyButton label={t("Copy message")} text={row.text} />}
        {turns !== null && (
          <MessageButton
            label={t("Fork from this response")}
            icon="git-fork"
            onClick={() => onFork!({ turns, summary: false })}
          />
        )}
        {isCurrent(row) && at < running && onReply && (
          <MessageButton
            label={t("Reply to this response")}
            icon="reply"
            onClick={() => onReply(citationOf(session, rows, at, row.text))}
          />
        )}
        <ReadAloudButton id={session + "-" + row.id} text={row.text} />
        {turns !== null && canSummarizeFork && (
          <MoreActions side="start">
            <MenuItem onClick={() => onFork!({ turns, summary: true })}>{t("Fork from here with a summary")}</MenuItem>
          </MoreActions>
        )}
      </RowActions>
    );
  }
}

function MoreActions({ side, children }: { side: "start" | "end"; children: ReactNode }) {
  const t = useTranslation();
  return (
    <Menu>
      <MenuTrigger aria-label={t("More actions")} title={t("More actions")} className={messageButton}>
        <Icon name="ellipsis" className="size-3" />
      </MenuTrigger>
      <MenuContent align={side}>{children}</MenuContent>
    </Menu>
  );
}

/** Which way a key pages the thread, or 0. */
function pageOf({ key, shiftKey, altKey, ctrlKey, metaKey }: KeyboardEvent) {
  if (altKey || ctrlKey || metaKey) return 0;
  if (key === " ") return shiftKey ? -1 : 1;
  if (shiftKey) return 0;
  return key === "PageUp" ? -1 : key === "PageDown" ? 1 : 0;
}

/** The thread's frame: a right click on a web link opens the link menu at the pointer (CHAT-50). */
function LinkMenuHost({
  onLinkMenu,
  onKeyDown,
  children,
}: {
  onLinkMenu: (link: { href: string; image: boolean }) => void;
  onKeyDown: (event: React.KeyboardEvent) => void;
  children: ReactNode;
}) {
  const { state, actions } = useContextMenu();
  return (
    <div
      ref={state.targetRef}
      className="relative h-full"
      onKeyDown={onKeyDown}
      onContextMenu={(event) => {
        const href = (event.target as Element).closest?.("a[href]")?.getAttribute("href");
        if (!href || linkMenu(href, true).length === 0) return;
        event.preventDefault();
        onLinkMenu({ href, image: !!(event.target as Element).closest?.('[data-slot="markdown-image"]') });
        actions.showMenu(event.clientX, event.clientY);
      }}
    >
      {children}
    </div>
  );
}

/** The rows T3 Code stacks into one work log. */
const WORK_LOG = new Set<Row["kind"]>([
  "tools",
  "thought",
  "thinking",
  "subagent",
  "plan",
  "permission",
  "question",
  "divider",
  "note",
]);

/** T3 Code's row spacing: 16px under a prompt and under a reply with its actions, 6px under a turn's head, none inside
 * a work log or before a provider error, 4px under an open group of calls, 8px under the rest. */
function rowPad(row: Row, next: Row | undefined, actions: boolean) {
  if (row.kind === "footer") return "pb-1.5";
  if (WORK_LOG.has(row.kind) && next && (WORK_LOG.has(next.kind) || next.kind === "banner")) return "pb-0";
  if (WORK_LOG.has(row.kind)) return "pb-2 has-[.work-list]:pb-1";
  return row.kind === "user" || actions ? "pb-4" : "pb-2";
}

/** The reports the agent filed in a turn, under its last row. */
function FeedbackCards({
  cards,
  session,
  onOpenTracker,
}: {
  cards: readonly FeedbackRequest[];
  session: string;
  onOpenTracker: () => void;
}) {
  return (
    <div
      data-find-ignore=""
      data-thread-feedback=""
      className="mx-auto flex w-full max-w-[46rem] min-w-0 flex-col gap-2 pb-2"
    >
      {cards.map((request) => (
        <FeedbackRequestCard key={request.id} request={request} thread={session} onOpenTracker={onOpenTracker} />
      ))}
    </div>
  );
}

/** Paints each match of `query` in the rows on screen; `current`, the n-th match of its row, in the stronger color.
 * Text the reader does not see as the row's, its screen-reader heading and its actions, is skipped.
 * shortcut: one registry for the window, so two threads finding at once paint only the last; name per view if lanes
 * need it. A match split across two text nodes (`**bold**` mid-word) is not painted. */
function paintMatches(scroller: HTMLElement, query: string, current: { row: number; nth: number } | undefined) {
  const needle = query.toLowerCase();
  const others: Range[] = [];
  const shown: Range[] = [];
  if (needle)
    for (const row of scroller.querySelectorAll<HTMLElement>("[data-index]")) {
      const ix = Number(row.dataset.index);
      const walker = document.createTreeWalker(row, NodeFilter.SHOW_TEXT, {
        acceptNode: (node) =>
          node.parentElement?.closest("[data-find-ignore]") ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT,
      });
      let nth = 0;
      for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const text = node.textContent!.toLowerCase();
        for (let at = text.indexOf(needle); at >= 0; at = text.indexOf(needle, at + needle.length)) {
          const range = new Range();
          range.setStart(node, at);
          range.setEnd(node, at + needle.length);
          (current?.row === ix && current.nth === nth ? shown : others).push(range);
          nth++;
        }
      }
    }
  CSS.highlights.set("find", new Highlight(...others));
  CSS.highlights.set("find-current", new Highlight(...shown));
}

/** The shown index of the reply still streaming, the last row of the turn that runs, or -1. */
function streamedReply(rows: readonly Row[], list: readonly Row[], running: number) {
  const last = rows.findLastIndex((row) => row.kind !== "footer");
  if (last < running || rows[last].kind !== "text") return -1;
  return list.findLastIndex((row) => row.id === rows[last].id);
}

/** The open parts of row `id` as one string, so a row whose parts did not change skips its render. */
function keysOf(open: ReadonlySet<string>, id: number) {
  const keys: string[] = [];
  for (const key of open) if (key === String(id) || key.startsWith(`${id}:`)) keys.push(key);
  return keys.sort().join(" ");
}

type RowProps = Pick<
  Props,
  "allowLocalImages" | "cwd" | "session" | "openBrowser" | "onOpenDiff" | "openSubagent" | "provider"
> & {
  row: Row;
  streaming: boolean;
  streamingMode: StreamingMode;
  markdown: MarkdownOptions;
  expanded: boolean;
  /** The thoughts in a group of work stand open. */
  thoughts: boolean;
  inlineDiffs: boolean;
  openKeys: string;
  /** Its request waits over the composer, with all it asks. */
  pending: boolean;
  /** The thread's open request, answered here. */
  answering?: Answering;
  /** It says what the running turn does now. */
  now: boolean;
  /** Its turn still runs. */
  current: boolean;
  /** The subagent whose request waits over the composer. */
  asking?: string;
  /** How many subagents of the turn it heads still run. */
  agents: number;
  /** The agent makes its context smaller now. */
  compacting: boolean;
  toggle: (key: string) => void;
  folded: boolean;
  onFold?: (id: number) => void;
  onRetry?: () => void;
};

/** The screen-reader heading T3 Code gives each message, outside the text find and copy read. */
function Author({ children }: { children: string }) {
  return (
    <h3 data-find-ignore="" className="sr-only select-none">
      {children}
    </h3>
  );
}

const RowView = memo(function RowView({
  allowLocalImages,
  session,
  cwd,
  openBrowser,
  row,
  streaming,
  streamingMode,
  markdown,
  expanded,
  thoughts,
  inlineDiffs,
  openKeys,
  pending,
  answering,
  now,
  current,
  asking,
  agents,
  compacting,
  provider,
  toggle,
  folded,
  onFold,
  openSubagent,
  onOpenDiff,
  onRetry,
}: RowProps) {
  const t = useTranslation();
  const isOpen = (part?: number) =>
    expanded !== openKeys.split(" ").includes(part === undefined ? `${row.id}` : `${row.id}:${part}`);
  const flip = (part?: number) => toggle(part === undefined ? `${row.id}` : `${row.id}:${part}`);
  const folds = foldedMessage(row);
  if (folds) return <FoldedMessage message={folds} markdown={markdown} open={isOpen()} onToggle={() => flip()} />;
  if (answering && hasCard(row, answering)) return <PendingRequest session={session} row={row} answering={answering} />;
  switch (row.kind) {
    case "user":
      return (
        <>
          <Author>{t("You")}</Author>
          <UserMessage
            cwd={cwd}
            text={row.text}
            attachments={row.attachments}
            markdown={markdown}
            open={isOpen()}
            onFold={() => flip()}
          />
        </>
      );
    case "text":
      return (
        <>
          <Author>{t("Agent")}</Author>
          <TextRow text={row.text} streaming={streaming} mode={streamingMode} markdown={markdown} />
        </>
      );
    case "sent":
      return (
        <>
          <Author>{t("Agent")}</Author>
          <div data-cite-source="" className="transcript-markdown px-1 py-0.5">
            <TranscriptMarkdown text={row.text} options={markdown} />
          </div>
        </>
      );
    case "thinking":
      return <ThinkingRow subagents={row.subagents} />;
    case "image":
      return <MediaImage src={`data:${row.mime};base64,${row.data}`} />;
    case "file":
      return (
        <div className="flex flex-col items-start gap-1.5">
          <SentAttachments paths={[row.path]} cwd={cwd} textBelow={false} />
        </div>
      );
    case "thought":
    case "tools":
      return (
        <WorkGroup
          row={row}
          session={session}
          cwd={cwd}
          live={now}
          open={isOpen()}
          onToggle={() => flip()}
          isPartOpen={(ix, thought) =>
            (thought ? thoughts : expanded) !== openKeys.split(" ").includes(`${row.id}:${ix}`)
          }
          onTogglePart={flip}
          inlineDiffs={inlineDiffs}
          markdown={markdown}
          onOpenDiff={onOpenDiff}
          openBrowser={openBrowser}
        />
      );
    case "html":
      if (row.app)
        return (
          <Suspense fallback={<p role="status">{t("Opening app…")}</p>}>
            <McpAppFrame key={row.app.key} session={session} app={row.app} onOpenLink={openBrowser} />
          </Suspense>
        );
      // Plain HTML has no script capability or access to the application.
      return (
        <Suspense fallback={<div className="h-[360px]" />}>
          <VisualReply localSession={allowLocalImages ? session : undefined} html={row.html} />
        </Suspense>
      );
    case "trigger":
      return <TriggerRow row={row} />;
    case "link_request":
      return <LinkRequestCard key={row.seq} session={session} row={row} />;
    case "gate":
      return <GateRow row={row} markdown={markdown} open={isOpen()} onToggle={() => flip()} />;
    case "subagent":
      return (
        <SubagentRows
          rows={[row, ...(row.more ?? [])]}
          running={current}
          asking={asking}
          provider={provider}
          all={isOpen()}
          onAll={() => flip()}
          onOpen={openSubagent && ((call) => openSubagent(session, call))}
        />
      );
    case "plan":
      return <TasksRow entries={row.entries} at={row.at} open={isOpen()} onToggle={() => flip()} />;
    case "permission":
      return <PermissionRow row={row} pending={pending} open={isOpen()} onToggle={() => flip()} />;
    case "question":
      return <QuestionRow row={row} pending={pending} markdown={markdown} open={isOpen()} onToggle={() => flip()} />;
    case "divider":
      return <DividerRow row={row} />;
    case "note":
      return <NoteRow text={row.text} compacting={compacting} />;
    case "banner":
      // T3 Code's activity row of a provider error: its title and time, the message under them.
      return (
        // Orca drops the polite "Agent failed" when an assertive alert follows it.
        <section role="alert" aria-live="polite" aria-label={t("Activity")} className="px-0.5 py-0.5">
          <div className="flex min-h-6 items-start gap-1.5 text-sm leading-[1.625]">
            <span className="flex size-6 shrink-0 items-center justify-center">
              <Icon name="circle-alert" className={cn("size-4", row.rateLimit ? "text-warning" : "text-danger")} />
            </span>
            <span
              className={cn(
                "min-w-0 flex-1 font-medium",
                row.rateLimit ? "text-[#b45309] dark:text-[#fbbf24]" : "text-[#b91c1c] dark:text-[#f87171]",
              )}
            >
              {row.rateLimit ? <LimitReached resetsAt={row.resetsAt} /> : t("Provider error")}
            </span>
            {row.at !== undefined && (
              <span className="me-1 shrink-0 leading-6">
                <Clock at={row.at} />
              </span>
            )}
          </div>
          {row.resetsAt === undefined && (
            <p className="ms-7.5 py-1 text-sm leading-[1.625] [overflow-wrap:anywhere] whitespace-pre-wrap text-foreground/80">
              {row.text}
            </p>
          )}
          {onRetry && (
            <div className="ms-7.5 pb-1">
              <Button size="sm" variant="secondary" className="min-h-6 gap-1 px-2 text-xs" onClick={onRetry}>
                <Icon name="rotate-ccw" className="size-3" />
                {t("Retry")}
              </Button>
            </div>
          )}
        </section>
      );
    case "footer":
      return (
        <TurnHead
          turn={row}
          agents={agents}
          compacting={compacting}
          folded={folded}
          onFold={onFold && (() => onFold(row.id))}
        />
      );
  }
});

/** With the reset time the zone is named, as in T3 Code: a limit's message from the provider may use another. */
function LimitReached({ resetsAt }: { resetsAt?: number }) {
  const { translate: t, time, formattingLocale } = useLocale();
  if (resetsAt === undefined) return t("Usage limit reached.");
  const { timeZone } = new Intl.DateTimeFormat().resolvedOptions();
  const resetTime = `${upcoming(resetsAt, Date.now(), time, formattingLocale, t)} (${timeZone})`;
  return t("Usage limit reached. Retry after {resetTime}.", { resetTime });
}

/** Mechanic 3: text streams into its last block; every finished block renders once. Mechanic 2: the reveal is paced.
 * CHAT-45: `paragraph` shows only the finished blocks of the reply still streaming. */
function TextRow({
  text,
  streaming,
  mode,
  markdown,
}: {
  text: string;
  streaming: boolean;
  mode: StreamingMode;
  markdown: MarkdownOptions;
}) {
  const t = useTranslation();
  const paced = useSmoothText(text, { streaming: streaming && mode === "live" });
  const words = streaming || text.trim() ? text : t("(empty response)");
  // A completed reply is available even when the web view stops animation frames in a hidden window.
  const visible = visibleText(streaming && mode === "live" ? paced.text : words, mode, streaming);
  const { finished, tail } = useMemo(() => finishedBlocks(visible), [visible]);
  const mounted = useRef(visible);
  const inBlocks = useRef(false);
  if (streaming && mode !== "live") inBlocks.current = true;
  // Each block keeps its element from when it comes, so it fades in once and is not drawn again in a group.
  if (inBlocks.current)
    return (
      <div
        data-cite-source=""
        data-streaming={visible === mounted.current ? undefined : ""}
        className="transcript-markdown px-1 py-0.5"
      >
        {splitBlocks(visible).map((block, ix) => (
          <Block key={ix} text={block} markdown={markdown} />
        ))}
      </div>
    );
  return (
    <div data-cite-source="" className="transcript-markdown px-1 py-0.5">
      {finished.map(([key, block]) => (
        <Block key={key} text={block} markdown={markdown} />
      ))}
      {/* The kit's own streaming mode fades in each word and pulses a caret: with 8 sessions streaming that alone
          missed the frame budget (--bench-streams p95 33 ms), so the open block only has its syntax closed. */}
      <TranscriptMarkdown
        // A synthetic closing fence would turn incomplete UI into a finished block.
        text={streaming && !/^(?:`{3,}|~{3,})\s*ui\b/m.test(tail) ? completeMarkdown(tail) : tail}
        options={markdown}
        streaming={streaming && mode === "live"}
      />
    </div>
  );
}

/** Finished blocks gather in groups of 8, one Markdown each: in --bench-streams 8 replies of 100 short blocks held 800
 * Markdown views, and groups cut peak RSS from 925 to 898 MB. A block renders alone, then once in its group. */
const GROUP = 8;

/** The finished blocks of `text`, whole groups first, each with its key, and the block still streaming. */
export function finishedBlocks(text: string) {
  const blocks = splitBlocks(text);
  const tail = blocks.pop() ?? "";
  const whole = blocks.length - (blocks.length % GROUP);
  const finished: [string, string][] = [];
  for (let at = 0; at < whole; at += GROUP) finished.push([`group ${at}`, blocks.slice(at, at + GROUP).join("\n\n")]);
  for (let at = whole; at < blocks.length; at++) finished.push([`block ${at}`, blocks[at]]);
  return { finished, tail };
}

const Block = memo(function Block({ text, markdown }: { text: string; markdown: MarkdownOptions }) {
  return <TranscriptMarkdown text={text} options={markdown} />;
});

export { splitBlocks };
