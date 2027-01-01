import { ContextMenuPanel, ContextMenuRoot, useContextMenu, type ContextMenuItem } from "@rokartur/ui/context-menu";
import { completeMarkdown } from "@rokartur/ui/markdown";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { useSmoothText } from "@rokartur/ui/streaming";
import { TextShimmer } from "@rokartur/ui/text-shimmer";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import { cn } from "cn";
import { appearanceSnapshot, subscribeAppearance } from "./appearance";
import { DiffPreview } from "./recorded-diff";
import type { RecordedDiff as Diff } from "./diff-request";
import {
  lazy,
  memo,
  Suspense,
  useCallback,
  useEffect,
  useSyncExternalStore,
  useImperativeHandle,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type ReactNode,
  type Ref,
} from "react";
import type { IconName } from "../icons";
import { promptLinkFor } from "./desktop-prompt-link";
import { FeedbackRequestCard } from "./diagnostics-feedback";
import { useFeedbackRequests, type FeedbackRequest } from "./diagnostics-ipc";
import { FEEDBACK_TRACKER_URL } from "./diagnostics-model";
import { FindBar } from "./find-bar";
import { Icon } from "./icon";
import { useLocale, type LocaleState, useTranslation } from "./internationalization";
import { PanelText } from "./panel-text";
import { pushHooks } from "./push-hooks";
import { secretOutcome, secretRequest } from "./secret-request";
import { sessions, type Tokens } from "./ipc";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Button, buttonClass } from "@rokartur/ui/button";
import { answerForgeLink } from "./forge-ipc";
import { mediaKind } from "./media";
import { MediaAttachment, MediaImage } from "./media-view";
import { linkedSessionOfCall } from "./linked-hosts-call";
import { pageOfCall } from "./page-view";
import { LinkedSessionCard } from "./linked-hosts-call-card";
import { PageCard } from "./page-view-card";
import { useReadingPosition } from "./read-aloud-tracking";
import { readAloud } from "./read-aloud";
import { ReadAloudButton } from "./read-aloud-bar";
import {
  findMatches,
  mentions,
  openRequest,
  promptComments,
  type Call,
  type Mention,
  type Row,
  type Thread,
  type TurnEnd,
  diffLines,
  outputDiff,
} from "./thread";
import { clickTarget, linkMenu, webUrl } from "./transcript-links";
import { TranscriptMarkdown, type MarkdownOptions } from "./transcript-markdown";
import {
  bareHead,
  CITATION_MAX,
  citationOf,
  feedbackPlaces,
  finalReplies,
  FOLD_FINISHED_TURNS,
  forkTurns,
  isCurrent,
  isRunning,
  shellResult,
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
  truncation,
  turnStarts,
  visibleText,
  type Citation,
  type ForkRequest,
  type Shown,
  type StreamingMode,
  type TranscriptSettings,
} from "./transcript-model";
import {
  expandFormulaEdges,
  pickSelection,
  SelectionToolbar,
  selectionText,
  type Picked,
} from "./transcript-selection";
import { transcriptPreferences, useDevicePreferences } from "./settings-store";
import { duration, workingFor } from "./transcript-status";
import { Code, isDiff, kindIcon, ToolPreview } from "./tool-preview";
import { widgetOfCall } from "./widgets-call";
import { WidgetCallCard } from "./widgets-card";

export type { Citation, ForkRequest, TranscriptSettings } from "./transcript-model";

const FOLD_AFTER = 12;
const FOLDED_LINES = 8;
const OUTPUT_TAIL = 40;
/** The lines the terminal shows of an edit's diff under its closed call. */
const INLINE_DIFF_LINES = 14;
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
  find(): void;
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
  onOpenDiff?: (path: string, change: Diff) => void;
  /** The session's stored records are read. Rows empty then are a new thread's, whose first prompt is held at the top
   * as any later one; rows empty before are only not read yet, and the history that comes holds nothing. */
  loaded?: boolean;
  /** Only the last turns are in `rows` so far. */
  partial?: boolean;
  /** `Thread.replayedTo`: a prompt under it is one of the history, not one just sent. */
  replayedTo?: number;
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
  const settings = { ...transcriptPreferences(useDevicePreferences()), ...props.settings };
  const { onFork, canSummarizeFork = false, onCite, onAskInSideChat, onReply, onRetry, onOpenDiff } = props;
  const toolCalls = settings.toolCalls ?? TRANSCRIPT_DEFAULTS.toolCalls;
  const wordWrap = settings.wordWrap ?? TRANSCRIPT_DEFAULTS.wordWrap;
  const math = settings.math ?? TRANSCRIPT_DEFAULTS.math;
  const markdown = useMemo<MarkdownOptions>(() => ({ wordWrap, math }), [wordWrap, math]);
  const scroller = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const scrolledTo = useRef(0);
  // The user's last wheel or key turned up. A slow scroll up stands still between its steps, still near the end.
  const turnedUp = useRef(false);
  const [behind, setBehind] = useState(false);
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
  const letGo = () => {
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
    for (const row of rows) if (row.kind === "footer" && row.ended !== null && !flipped.has(row.id)) ids.add(row.id);
    return ids;
  }, [rows, flipped, toolCalls, expanded]);
  const fold = useCallback((id: number) => {
    following.current = false;
    setFlipped((flipped) => {
      const next = new Set(flipped);
      if (!next.delete(id)) next.add(id);
      return next;
    });
  }, []);

  const finding = find !== null;
  const shown = useMemo(
    () => shownRows(rows, { toolCalls, streaming: streamingMode, finding, folded }),
    [rows, toolCalls, streamingMode, finding, folded],
  );
  const list = shown.rows;
  const running = useMemo(() => runningFrom(rows), [rows]);
  const asked = openRequest(rows);
  const final = useMemo(() => finalReplies(rows, running), [rows, running]);
  const matches = useMemo(() => (find ? findMatches(list, find.query) : []), [list, find?.query]);
  const current = find ? matches[find.at] : undefined;
  // Keep the text between both ends of a native drag in the DOM, even after it leaves the overscan.
  const [selectedRows, setSelectedRows] = useState<[number, number] | null>(null);
  const wasPartial = useRef(false);
  useEffect(() => {
    wasPartial.current = partial;
  }, [partial]);
  const virtual = useVirtualizer({
    rangeExtractor: useCallback(
      (range: Parameters<typeof defaultRangeExtractor>[0]) => {
        const visible = defaultRangeExtractor(range);
        if (!selectedRows) return visible;
        const [first, last] = selectedRows;
        const pinned = new Set(visible);
        for (let i = first; i <= last && i < range.count; i++) pinned.add(i);
        return Array.from(pinned).sort((a, b) => a - b);
      },
      [selectedRows],
    ),
    // The earlier turns come in above the rows on the screen, which stay where they are.
    anchorTo: wasPartial.current && !partial ? "end" : "start",
    count: list.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => 64,
    getItemKey: (ix) => list[ix].id,
    overscan: 6,
    paddingStart: LIST_START,
    paddingEnd: LIST_END,
  });
  // Mechanic 10: a row opened or closed keeps its trigger where it was, so the follow stops; it resumes at the end.
  const toggle = useCallback((key: string) => {
    following.current = false;
    setOpen((open) => {
      const next = new Set(open);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  }, []);
  const streamed = live ? findLastText(list, shown, running) : -1;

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
      if (!element) return;
      if (heldTop.current !== null) element.scrollTop = heldTop.current;
      else if (following.current) element.scrollTop = element.scrollHeight;
    });
  });
  useEffect(() => () => cancelAnimationFrame(pinning.current), []);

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

  const openFind = () => {
    setFind((find) => find ?? { query: "", at: 0 });
    requestAnimationFrame(() => findInput.current?.select());
  };
  const closeFind = () => {
    setFind(null);
    scroller.current!.focus();
  };
  const stepFind = (by: number) =>
    setFind((find) =>
      find && matches.length > 0 ? { ...find, at: (find.at + by + matches.length) % matches.length } : find,
    );
  const releaseEnd = () => {
    following.current = false;
    letGo();
  };
  const showRow = (ix: number) => {
    releaseEnd();
    virtual.scrollToIndex(ix, { align: "start" });
  };
  useReadingPosition(session, scroller, list, showRow, releaseEnd);
  const toEnd = () => {
    following.current = true;
    setBehind(false);
    // Without the room under a held prompt the end is where the next frame pins it.
    if (anchored.current) setAnchor(null);
    else scroller.current!.scrollTop = scroller.current!.scrollHeight;
  };

  const follow = () => {
    following.current = true;
    if (anchored.current) setAnchor(null);
  };

  // CHAT-60: the turns, and the row at the top of the view they step from.
  const starts = useMemo(() => turnStarts(list), [list]);
  const top = virtual.range?.startIndex ?? 0;
  const bottom = virtual.range?.endIndex ?? top;
  const [closedVisual, setClosedVisual] = useState<number | null>(null);
  const lastVisual = useMemo(() => list.findLastIndex((row) => row.kind === "html" && !row.app), [list]);
  const mini = lastVisual >= 0 && lastVisual < top ? list[lastVisual] : undefined;
  const stepTo = (by: 1 | -1) => {
    const target = stepTurn(starts, top, by);
    if (target !== null) showRow(target);
  };

  // A citation's source, marked for a moment when the composer's chip leads back to it.
  const [flash, setFlash] = useState<number | null>(null);
  useEffect(() => {
    if (flash === null) return;
    const timer = setTimeout(() => setFlash(null), 1600);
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

  const reveal = (id: number) => {
    const ix = list.findIndex((row) => row.id === id);
    if (ix < 0) return false;
    following.current = false;
    letGo();
    virtual.scrollToIndex(ix, { align: "center" });
    setFlash(id);
    return true;
  };

  const api = useRef<ThreadViewHandle>(null!);
  api.current = {
    find: openFind,
    toggleDetails() {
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
      letGo();
      following.current = false;
      element.scrollTop += direction * element.clientHeight;
      if (direction > 0 && element.scrollTop + element.clientHeight >= element.scrollHeight - 1) toEnd();
    },
    previousTurn: () => stepTo(-1),
    nextTurn: () => stepTo(1),
    citeSelection: cite,
    reveal,
  };
  useImperativeHandle(
    ref,
    () => ({
      find: () => api.current.find(),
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

  // Links stay in the app's window: the page hands each one to `onLink`, never a script or data link.
  const click = (event: React.MouseEvent) => {
    // The right button is an aux click too; it opens the link's menu.
    if (event.button > 1) return;
    const link = (event.target as HTMLElement).closest("a[href]");
    if (!link) return;
    event.preventDefault();
    const target = clickTarget(link.getAttribute("href")!);
    if (target !== null) onLink(target, event.metaKey || event.ctrlKey);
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
  // T3 Code's minimap shows in the margin left of the chat column, always once it is 48px wide.
  const pad = typeof window !== "undefined" && window.innerWidth >= 640 ? 48 : 12;
  const gutter = Math.max(0, (viewport.width - Math.min(LANE, viewport.width - 2 * pad)) / 2);

  return (
    <ContextMenuRoot label="Link actions" items={linkItems}>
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
          aria-label="Thread"
          // A log is live by itself: Orca read "Working for" every second and VoiceOver the whole thread each turn.
          aria-live="off"
          aria-busy={live}
          // Focusable, so a click in the thread gives it the keys: the arrows scroll it and mod+f finds in it.
          tabIndex={0}
          className="h-full overflow-y-auto"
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
            if (atEnd && !held && !up) follow();
            setBehind(!atEnd && !held);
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
              const actions = rowActions(row, at);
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
                  className="absolute top-0 left-0 w-full px-3 sm:px-12"
                  style={{ transform: `translateY(${item.start}px)` }}
                >
                  <div
                    className={cn(
                      "group relative mx-auto w-full rounded-control transition-[background-color] duration-(--duration-considered) ease-standard",
                      (row.kind !== "html" || row.app) && "max-w-[46rem]",
                      rowPad(row, actions !== null),
                      flash === row.id && "bg-selected",
                    )}
                  >
                    <RowView
                      allowLocalImages={props.allowLocalImages}
                      cwd={props.cwd}
                      session={session}
                      openBrowser={openBrowser}
                      row={row}
                      pending={(row.kind === "question" && row.answer === null && at >= running) || row === asked}
                      streaming={item.index === streamed}
                      streamingMode={streamingMode}
                      markdown={markdown}
                      openKeys={keysOf(open, row.id)}
                      expanded={expandedByDefault(row)}
                      inlineDiffs={props.hostPreferences?.inline_diffs ?? false}
                      toggle={toggle}
                      folded={folded.has(row.id)}
                      onFold={toolCalls === "zen" || bareHead(rows, at, final) ? undefined : fold}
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
          </div>
          {props.commandText && (
            <details key={props.commandText.command} className="mx-auto max-w-[46rem] px-3 py-2 text-sm text-secondary">
              <summary className="cursor-pointer">* {props.commandText.command} · Only in this tab</summary>
              <pre className="mt-2 max-h-60 overflow-auto font-mono text-xs leading-5 whitespace-pre-wrap select-text">
                {props.commandText.text}
              </pre>
            </details>
          )}
        </div>
        {mini?.kind === "html" && closedVisual !== mini.id && (
          <Suspense fallback={null}>
            <VisualReply
              localSession={props.allowLocalImages ? session : undefined}
              html={mini.html}
              mini={{ back: () => showRow(lastVisual), close: () => setClosedVisual(mini.id) }}
            />
          </Suspense>
        )}
        <TurnRail
          list={list}
          starts={starts}
          top={top}
          bottom={bottom}
          gutter={gutter}
          frame={{ top: -viewport.top, height: window.innerHeight }}
          onPick={showRow}
        />
        {find && (
          <FindBar
            label="Find in thread"
            inputRef={findInput}
            query={find.query}
            count={
              find.query === "" ? "" : matches.length === 0 ? t("No matches") : `${find.at + 1} of ${matches.length}`
            }
            onQuery={(query) => setFind({ query, at: 0 })}
            onStep={stepFind}
            onClose={closeFind}
          />
        )}
        {behind && !anchor?.held && (
          <div className="absolute bottom-3 left-1/2 -translate-x-1/2 rounded-control bg-surface-raised shadow-raised transition-[opacity,translate] duration-(--duration-standard) ease-enter starting:translate-y-2 starting:opacity-0">
            <Button type="button" variant="secondary" size="sm" onClick={toEnd}>
              <Icon name="arrow-down" />
              {t("Scroll to bottom")}
            </Button>
          </div>
        )}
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
              onCopy: () => void navigator.clipboard.writeText(picked.text),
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

  /** The actions under a prompt or a reply: copy for every row, the rest only on the model's current history. */
  function rowActions(row: Row, at: number) {
    const current = isCurrent(row);
    if (row.kind === "user") {
      const link = promptLinkFor(row.text);
      return (
        <RowActions side="end" at={row.at}>
          {current && onRewind && (
            <ActionButton
              label="Rewind to here"
              icon="undo-2"
              onClick={() => onRewind(promptsBefore(rows, at), row.text)}
            />
          )}
          {current && onEditPrompt && (
            <ActionButton label="Edit as a new prompt" icon="pencil" onClick={() => onEditPrompt(row.text)} />
          )}
          <CopyAction label="Copy message" text={row.text} />
          {link && <CopyAction label="Copy prompt link" icon="external-link" text={link} />}
        </RowActions>
      );
    }
    // As T3 Code, a reply offers its actions once its turn is over, and only the turn's last reply.
    if (row.kind !== "sent" && !(row.kind === "text" && final.has(at))) return null;
    const turns = onFork ? forkTurns(rows, at) : null;
    const finished = at < running;
    return (
      <RowActions side="start">
        <CopyAction label="Copy message" text={row.text} />
        {turns !== null && (
          <ActionButton
            label="Fork from this response"
            icon="git-branch"
            onClick={() => onFork!({ turns, summary: false })}
          />
        )}
        {current && finished && onReply && (
          <ActionButton
            label="Reply to this response"
            icon="message-circle"
            onClick={() => onReply(citationOf(session, rows, at, row.text))}
          />
        )}
        <ReadAloudButton id={session + "-" + row.id} text={row.text} />
        {turns !== null && canSummarizeFork && (
          <Menu>
            <MenuTrigger
              aria-label={t("More actions")}
              title={t("More actions")}
              className={buttonClass({ variant: "ghost", size: "icon-xs" })}
            >
              <Icon name="ellipsis" className="size-3.5" />
            </MenuTrigger>
            <MenuContent align="start">
              <MenuItem onClick={() => onFork!({ turns, summary: true })}>Fork from here with a summary</MenuItem>
            </MenuContent>
          </Menu>
        )}
      </RowActions>
    );
  }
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

/** T3 Code's row spacing: 16px under a prompt and under a reply with its actions, 6px under a turn's head, 8px under
 * the rest. */
function rowPad(row: Row, actions: boolean) {
  if (row.kind === "footer") return "pb-1.5";
  return row.kind === "user" || actions ? "pb-4" : "pb-2";
}

/** Under a prompt or a reply, shown on hover or focus: a prompt's at its bubble's end with the time it was sent, as T3
 * Code's user message row, a reply's under its start, as its assistant message meta row. */
function RowActions({ side, at, children }: { side: "start" | "end"; at?: number; children: ReactNode }) {
  const locale = useLocale();
  return (
    <div
      data-find-ignore=""
      className={cn(
        "flex items-center text-xs tabular-nums opacity-0 transition-opacity duration-(--duration-fast) ease-standard group-hover:opacity-100 focus-within:opacity-100 pointer-coarse:opacity-100",
        side === "end"
          ? "ms-auto mt-1 w-full max-w-[80%] justify-end gap-0.5 pe-1 pointer-coarse:max-w-full pointer-coarse:flex-wrap pointer-coarse:whitespace-nowrap"
          : "mt-1.5 gap-2 px-1",
      )}
    >
      {at !== undefined && <span className="px-1 text-muted">{clock(at, locale)}</span>}
      {children}
    </div>
  );
}

/** When a prompt was sent, as T3 Code stamps its rows: the time on its day, "yesterday at" it, or after the date. */
function clock(at: number, locale: LocaleState, now = Date.now()) {
  const date = new Date(at);
  const time = locale.time(date);
  const day = (when: Date) => Math.floor((when.getTime() - when.getTimezoneOffset() * 60_000) / 86_400_000);
  const today = new Date(now);
  const days = day(today) - day(date);
  if (days <= 0) return time;
  if (days === 1) return `yesterday at ${time}`;
  const year = date.getFullYear() === today.getFullYear() ? {} : { year: "numeric" as const };
  return `${date.toLocaleDateString(locale.formattingLocale, { ...year, month: "numeric", day: "numeric" })} ${time}`;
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

function ActionButton({ label, icon, onClick }: { label: string; icon: IconName; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      onClick={onClick}
      className={cn(buttonClass({ variant: "ghost", size: "icon-xs" }), "press")}
    >
      <Icon name={icon} className="size-3.5" />
    </button>
  );
}

/** T3 Code's MessageCopyButton: a check for a moment once the text is on the clipboard. */
function CopyAction({ label, text, icon = "copy" }: { label: string; text: string; icon?: IconName }) {
  const [copied, setCopied] = useState(false);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1600);
    return () => clearTimeout(timer);
  }, [copied]);
  return (
    <ActionButton
      label={label}
      icon={copied ? "check" : icon}
      onClick={() => void navigator.clipboard.writeText(text).then(() => setCopied(true))}
    />
  );
}

/** T3 Code's TimelineMinimap: a strip per prompt on a rail centred in the margin left of the chat column, 8px apart up to
 * the height left free, each lit while its turn is on screen. A click on a strip shows that turn, a drag along the rail
 * scrolls through the rows; "Previous turn" and "Next turn" over and under the rail step from the row at the top of the
 * view. From two turns; in a margin under 48px only on hover. It centres in `frame`, the window's height: T3 Code's
 * timeline runs under its composer, so its rail centres on the window. Adapted from T3 Code,
 * apps/web/src/components/chat/TimelineMinimap.tsx and MessagesTimeline.logic.ts at
 * 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026 T3 Tools Inc. MIT license in
 * public/licenses/t3-code-MIT.txt. shortcut: one strip per prompt even where they crowd, so each stays a button. */
function TurnRail({
  list,
  starts,
  top,
  bottom,
  gutter,
  frame,
  onPick,
}: {
  list: readonly Row[];
  starts: readonly number[];
  top: number;
  bottom: number;
  gutter: number;
  frame: { top: number; height: number };
  onPick: (ix: number) => void;
}) {
  if (starts.length < 2) return null;
  // T3 Code's hit strip: 32px in from the edge, up to 40px wide; in a narrow margin 8px at the edge.
  const strip = gutter < 46 ? { left: 0, width: Math.min(8, gutter) } : { left: 32, width: Math.min(40, gutter - 32) };
  const reach = strip.width >= 14;
  const pick = (event: React.PointerEvent<HTMLElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    const fraction = Math.min(1, Math.max(0, (event.clientY - box.top) / box.height));
    onPick(Math.min(list.length - 1, Math.floor(fraction * list.length)));
  };
  const previous = stepTurn(starts, top, -1);
  const next = stepTurn(starts, top, 1);
  const last = starts.length - 1;
  return (
    <div
      className={cn(
        "pointer-events-none absolute left-0 z-10 w-18 select-none",
        gutter < 48 &&
          "opacity-0 transition-opacity duration-(--duration-fast) ease-standard hover:opacity-100 focus-within:opacity-100",
      )}
      style={frame}
    >
      <div
        className="pointer-events-auto absolute top-1/2 -translate-y-1/2"
        style={{
          height: `min(${Math.max(1, last * 8)}px, max(4rem, calc(100% - 14.75rem)))`,
          left: strip.left,
          width: strip.width,
        }}
      >
        <StepButton
          label="Previous turn"
          icon="chevron-up"
          target={previous}
          reach={reach}
          onPick={onPick}
          className="bottom-[calc(100%+6px)]"
        />
        <nav
          aria-label="Turns"
          className="absolute inset-0 cursor-pointer"
          // A press on a strip is its click; a drag picks the row under the pointer.
          onPointerDown={(event) => {
            if (event.target === event.currentTarget) pick(event);
          }}
          onPointerMove={(event) => {
            if (event.buttons !== 1) return;
            event.currentTarget.setPointerCapture(event.pointerId);
            pick(event);
          }}
        >
          {starts.map((ix, n) => {
            const row = list[ix];
            const text = row.kind === "user" ? row.text.split("\n")[0].slice(0, 80) : "";
            const end = n < last ? starts[n + 1] : list.length;
            const lit = ix <= bottom && end > top;
            return (
              <button
                key={row.id}
                type="button"
                title={text}
                aria-label={text}
                onClick={() => onPick(ix)}
                className="group/tick absolute left-0 flex w-6 -translate-y-1/2 items-center"
                // Each strip's button reaches halfway to its neighbours, so a crowded rail keeps every one in reach.
                style={{ top: `${(n / last) * 100}%`, height: `max(2px, ${100 / last}%)` }}
              >
                <span
                  className={cn(
                    "h-0.5 w-6 origin-left scale-x-[0.333] rounded-full transition-transform duration-(--duration-fast) ease-standard group-hover/tick:scale-x-100",
                    lit ? "bg-foreground/55" : "bg-muted/25 group-hover/tick:bg-muted/60",
                  )}
                />
              </button>
            );
          })}
        </nav>
        <StepButton
          label="Next turn"
          icon="chevron-down"
          target={next}
          reach={reach}
          onPick={onPick}
          className="top-[calc(100%+6px)]"
        />
      </div>
    </div>
  );
}

function StepButton({
  label,
  icon,
  target,
  reach,
  onPick,
  className,
}: {
  label: string;
  icon: IconName;
  target: number | null;
  reach: boolean;
  onPick: (ix: number) => void;
  className: string;
}) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      disabled={target === null}
      onClick={() => target !== null && onPick(target)}
      className={cn(
        "press absolute left-1 z-10 flex size-5 -translate-x-1/2 items-center justify-center rounded-sm text-secondary opacity-0 hover:bg-hover hover:text-foreground hover:opacity-100 focus-visible:opacity-100 disabled:text-muted",
        reach ? "pointer-events-auto" : "pointer-events-none",
        className,
      )}
    >
      <Icon name={icon} className="size-4" />
    </button>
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

/** The shown index of the reply still streaming: the last text row of the turn that runs, or -1. */
function findLastText(list: readonly Row[], shown: Shown, running: number) {
  for (let ix = list.length - 1; ix >= 0; ix--) {
    if (sourceOf(shown, ix) < running) return -1;
    if (list[ix].kind === "text") return ix;
  }
  return -1;
}

/** The open parts of row `id` as one string, so a row whose parts did not change skips its render. */
function keysOf(open: ReadonlySet<string>, id: number) {
  const keys: string[] = [];
  for (const key of open) if (key === String(id) || key.startsWith(`${id}:`)) keys.push(key);
  return keys.sort().join(" ");
}

type RowProps = Pick<Props, "allowLocalImages" | "cwd" | "session" | "openBrowser" | "onOpenDiff" | "openSubagent"> & {
  row: Row;
  streaming: boolean;
  streamingMode: StreamingMode;
  markdown: MarkdownOptions;
  expanded: boolean;
  inlineDiffs: boolean;
  openKeys: string;
  /** Its request waits over the composer, with all it asks. */
  pending: boolean;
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

function LinkDecision({ session, row }: { session: string; row: Extract<Row, { kind: "link_request" }> }) {
  const t = useTranslation();
  const client = useQueryClient();
  const decision = useMutation({
    mutationFn: (linked: boolean) => answerForgeLink(session, row.link, row.number, row.seq!, linked),
    onSuccess: async () => {
      await Promise.all(
        ["forge-links", "forge-item", "sessions", "sidebar"].map((key) =>
          client.invalidateQueries({ queryKey: [key] }),
        ),
      );
    },
  });
  if (row.answer !== null || decision.isSuccess)
    return <span className="text-secondary">{(row.answer ?? decision.variables) ? "Linked" : "Dismissed"}</span>;
  if (row.seq === undefined || !["pr", "issue"].includes(row.link) || row.number < 1)
    return <span className="text-secondary">{t("Unavailable")}</span>;
  return (
    <div className="flex flex-wrap gap-1">
      <Button size="sm" variant="secondary" disabled={decision.isPending} onClick={() => decision.mutate(true)}>
        {t("Link")}
      </Button>
      <Button size="sm" variant="ghost" disabled={decision.isPending} onClick={() => decision.mutate(false)}>
        {t("Dismiss")}
      </Button>
      {decision.isError && (
        <span role="alert" className="text-danger">
          {String(decision.error)}
        </span>
      )}
    </div>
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
  inlineDiffs,
  openKeys,
  pending,
  toggle,
  folded,
  onFold,
  openSubagent,
  onOpenDiff,
  onRetry,
}: RowProps) {
  const t = useTranslation();
  const locale = useLocale();
  const isOpen = (part?: number) =>
    expanded !== openKeys.split(" ").includes(part === undefined ? `${row.id}` : `${row.id}:${part}`);
  const flip = (part?: number) => toggle(part === undefined ? `${row.id}` : `${row.id}:${part}`);
  const sender = followUpSender(row);
  if (sender && (row.kind === "trigger" || row.kind === "user"))
    return (
      <div>
        <Disclosure open={isOpen()} icon="inbox" label={sender} onClick={() => flip()} />
        {isOpen() && (
          <p className="ps-6 text-sm break-words whitespace-pre-wrap text-secondary">
            <PanelText text={row.text} />
          </p>
        )}
      </div>
    );
  switch (row.kind) {
    case "user":
      return (
        <>
          <Author>{t("You")}</Author>
          <UserRow cwd={cwd} text={row.text} attachments={row.attachments} open={isOpen()} onFold={() => flip()} />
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
    case "thought":
      return (
        <div>
          <Disclosure open={isOpen()} label="Thinking" onClick={() => flip()} />
          <p className={cn("ps-6 text-sm whitespace-pre-wrap text-secondary", !isOpen() && "line-clamp-2")}>
            {isOpen() ? row.text : row.text.split("\n", 2).join("\n")}
          </p>
        </div>
      );
    case "image":
      return <MediaImage src={`data:${row.mime};base64,${row.data}`} />;
    case "tools":
      // A Page the agent sent, or a Home Screen widget it set, is a result, not work: its card stays where a fold or
      // the mode hides its call.
      return (
        <>
          {row.calls.some((call) => !shellResult(call)) && (
            <ToolsRow
              calls={row.calls.filter((call) => !shellResult(call))}
              isOpen={isOpen}
              flip={flip}
              inlineDiffs={inlineDiffs}
              onOpenDiff={onOpenDiff}
            />
          )}
          {[...row.calls, ...(row.cards ?? [])].map((call) => {
            if (shellResult(call))
              return (
                <div key={call.id} data-shell-result={call.status}>
                  <p className={cn("text-xs", call.status === "failed" ? "text-danger" : "text-secondary")}>
                    {isRunning(call)
                      ? "Running command…"
                      : call.status === "completed"
                        ? "Command completed"
                        : "Command failed"}
                  </p>
                  <CallDetail call={call} />
                </div>
              );
            const page = pageOfCall(call);
            if (page) return <PageCard key={call.id} page={page} onOpen={openBrowser} />;
            const started = linkedSessionOfCall(call);
            if (started) return <LinkedSessionCard key={call.id} started={started} />;
            const widget = widgetOfCall(call);
            return widget && <WidgetCallCard key={call.id} widget={widget} />;
          })}
        </>
      );
    case "html":
      if (row.app)
        return (
          <Suspense fallback={<p role="status">Opening app…</p>}>
            <McpAppFrame key={row.app.key} session={session} app={row.app} onOpenLink={openBrowser} />
          </Suspense>
        );
      // Plain HTML has no script capability or access to the application.
      return (
        <Suspense fallback={<div className="h-[360px]" />}>
          <VisualReply localSession={allowLocalImages ? session : undefined} html={row.html} />
        </Suspense>
      );
    case "report":
      return (
        <Card>
          <CardHead icon="bot">Report from {row.title}</CardHead>
          <div data-cite-source="" className="transcript-markdown">
            <TranscriptMarkdown text={row.text} options={markdown} />
          </div>
        </Card>
      );
    case "trigger": {
      const [icon, lead]: [IconName, string] =
        row.trigger === "schedule"
          ? ["calendar", "Started by a schedule"]
          : row.context
            ? ["inbox", `Kept for the next prompt (${row.trigger})`]
            : ["bell", `Woke on ${row.trigger}`];
      return (
        <div className="flex items-center gap-2 text-sm text-secondary">
          <Icon name={icon} />
          <span className="shrink-0 font-medium">{lead}</span>
          <span className="min-w-0 truncate">{row.text}</span>
        </div>
      );
    }
    case "link_request": {
      const noun = row.link === "pr" ? "pull request" : "issue";
      return (
        <Card>
          <div className="flex items-center gap-2 text-sm">
            <Icon name="github" className="text-secondary" />
            <span className="min-w-0 flex-1">
              The agent asks to link {noun} #{row.number} to this session
            </span>
            <LinkDecision key={row.seq} session={session} row={row} />
          </div>
        </Card>
      );
    }
    case "gate":
      return (
        <Card>
          <CardHead icon="triangle-alert" iconClass="text-warning">
            {row.decided ? "Decision sent" : "Needs your decision: answer in the composer"}
          </CardHead>
          <div className="transcript-markdown">
            <TranscriptMarkdown text={row.text} options={markdown} />
          </div>
        </Card>
      );
    case "subagent": {
      const state = row.call.group?.status ?? row.call.status;
      const status = state === "completed" ? "done" : state === "failed" || state === "stopped" ? state : "running";
      const steps = row.steps.length === 1 ? "1 step" : `${row.steps.length} steps`;
      const report = row.steps.map(message).findLast((text) => text !== null);
      return (
        <Card>
          <CardHead icon="bot">
            {openSubagent && session ? (
              <button
                type="button"
                className="w-full cursor-pointer truncate text-start hover:underline"
                onClick={() => openSubagent(session, row.call.id)}
              >
                {row.call.title}
              </button>
            ) : (
              row.call.title
            )}
          </CardHead>
          <p className={cn("text-xs", status === "failed" ? "text-danger" : "text-secondary")}>
            Subagent, {steps}, {status}
          </p>
          {report && <p className="text-sm text-secondary">{report}</p>}
        </Card>
      );
    }
    case "plan":
      return (
        <Card>
          <div data-cite-source="" className="flex flex-col gap-2">
            <p className="text-sm font-medium">{t("Tasks")}</p>
            {row.entries.map((entry, ix) => (
              <div key={ix} className="flex items-center gap-2 text-sm">
                <Icon
                  name={
                    entry.status === "completed"
                      ? "circle-check"
                      : entry.status === "in_progress"
                        ? "loader-circle"
                        : "square"
                  }
                  className={
                    entry.status === "completed"
                      ? "text-success glow"
                      : entry.status === "in_progress"
                        ? ""
                        : "text-secondary"
                  }
                />
                <span className={cn(entry.status === "completed" && "text-secondary line-through")}>
                  {entry.content}
                </span>
              </div>
            ))}
          </div>
        </Card>
      );
    case "permission":
      if (pending)
        return (
          <div className="flex items-center gap-2.5 px-1.5 py-0.5 text-sm">
            <Icon name="triangle-alert" className="size-4 shrink-0 text-warning" />
            Approval requested
          </div>
        );
      return (
        <Card>
          <CardHead icon="triangle-alert" iconClass="text-warning">
            {row.title}
          </CardHead>
          {/* An open question shows its hooks beside its buttons. */}
          {(row.answer !== null || !pushHooks(row.tool)) && <ToolPreview tool={row.tool} />}
          <p className="text-xs text-secondary">{row.answer ?? "not answered"}</p>
        </Card>
      );
    case "question": {
      if (pending)
        return (
          <div className="flex items-center gap-2.5 px-1.5 py-0.5 text-sm">
            <Icon name="message-circle" className="size-4 shrink-0 text-secondary" />
            Input requested
          </div>
        );
      const secret = secretRequest(row.schema);
      if (secret)
        return (
          <div className="flex min-w-0 items-center gap-2.5 px-1.5 py-0.5 text-sm text-secondary">
            <Icon name={row.answer?.startsWith("answered") ? "check" : "minus"} className="size-4 shrink-0" />
            <span className="min-w-0 wrap-anywhere">
              {secret.label} · {secretOutcome(row.answer)}
            </span>
          </div>
        );
      return (
        <Card>
          <div className="transcript-markdown">
            <TranscriptMarkdown text={row.message} options={markdown} />
          </div>
          <p className="text-xs text-secondary">{row.answer ?? "not answered"}</p>
        </Card>
      );
    }
    case "divider":
      return (
        <div role="separator" className="flex items-center gap-3 text-xs text-secondary">
          <span className="h-px flex-1 bg-border" />
          {row.text}
          <span className="h-px flex-1 bg-border" />
        </div>
      );
    case "note": {
      const match = /^\[([^\]]+)\] /.exec(row.text);
      return (
        <p
          className={cn("text-sm whitespace-pre-wrap", /error|fail/i.test(row.text) ? "text-danger" : "text-secondary")}
        >
          <span className="font-medium">* {match?.[1] ?? "agent"}: </span>
          <span>{row.text.slice(match?.[0].length ?? 0)}</span>
        </p>
      );
    }
    case "banner":
      // T3 Code's activity row of a provider error: its title and time, the message under them.
      return (
        // Orca drops the polite "Agent failed" when an assertive alert follows it.
        <section role="alert" aria-live="polite" aria-label="Activity" className="px-0.5 py-0.5">
          <div className="flex min-h-6 items-start gap-1.5 text-sm leading-[1.625]">
            <span className="flex size-6 shrink-0 items-center justify-center">
              <Icon
                name={row.rateLimit ? "triangle-alert" : "circle-alert"}
                className={cn("size-4 glow", row.rateLimit ? "text-warning" : "text-danger")}
              />
            </span>
            <span className={cn("min-w-0 flex-1 font-medium", row.rateLimit ? "text-warning" : "text-danger")}>
              {row.rateLimit ? "Rate limited" : "Provider error"}
            </span>
            {onRetry && (
              <Button type="button" variant="secondary" size="xs" className="shrink-0" onClick={onRetry}>
                <Icon name="refresh-cw" className="size-3.5" />
                {t("Retry")}
              </Button>
            )}
            {row.at !== undefined && (
              <span className="shrink-0 pt-0.5 text-xs text-muted tabular-nums">{clock(row.at, locale)}</span>
            )}
          </div>
          <p className="ms-7.5 py-1 text-sm leading-[1.625] [overflow-wrap:anywhere] whitespace-pre-wrap text-foreground/80">
            {row.text}
          </p>
        </section>
      );
    case "footer":
      return (
        <FooterRow
          started={row.started}
          timing={row.timing}
          ended={row.ended}
          compacted={row.compacted}
          folded={folded}
          onFold={onFold && (() => onFold(row.id))}
        />
      );
  }
});

function UserRow({
  cwd,
  text,
  attachments,
  open,
  onFold,
}: {
  cwd?: string;
  text: string;
  attachments: string[];
  open: boolean;
  onFold: () => void;
}) {
  const t = useTranslation();
  const lines = text.split("\n");
  const long = lines.length > FOLD_AFTER;
  const comments = promptComments(text);
  const chips = mentions(text);
  let imageNumber = 0;
  return (
    <div className="flex flex-col items-end gap-1">
      <div className="relative max-w-[80%] min-w-0 rounded-surface bg-(--transcript-message-surface) p-3 text-sm leading-[1.625] [overflow-wrap:anywhere] text-foreground">
        {comments ? (
          <div className="flex flex-col gap-2">
            <p className="text-xs text-secondary">Review comments</p>
            {comments.map(([anchor, comment], ix) => (
              <div key={ix}>
                <p className="font-mono text-xs text-secondary">{anchor}</p>
                <p className="whitespace-pre-wrap">{comment}</p>
              </div>
            ))}
          </div>
        ) : (
          <>
            <p className="whitespace-pre-wrap">{long && !open ? lines.slice(0, FOLDED_LINES).join("\n") : text}</p>
            {long && (
              <button
                type="button"
                onClick={onFold}
                className="press pt-1 text-xs text-secondary hover:text-foreground"
              >
                {open ? t("Show less") : t("Show more")}
              </button>
            )}
          </>
        )}
      </div>
      {(chips.length > 0 || attachments.length > 0) && (
        <div className="flex flex-wrap justify-end gap-1">
          {chips.map((mention) => (
            <MentionChip key={`${mention.kind}:${mention.value}`} mention={mention} />
          ))}
          {attachments.map((path, ix) => {
            // A terminal clipboard image has no path. Its slot can skip an image removed from the draft.
            const slot = /^Image ([1-9]\d*)$/.exec(path)?.[1];
            if (slot) imageNumber = Number(slot);
            const number = slot ? imageNumber : mediaKind(path) === "image" ? ++imageNumber : 0;
            return (
              <div key={ix + ":" + path} className="flex min-w-0 flex-col items-center gap-1">
                {!slot && <MediaAttachment path={path} cwd={cwd} />}
                {number > 0 && (
                  <span data-image-index={number} className="text-xs text-secondary">
                    [Image #{number}]
                  </span>
                )}
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}

function MentionChip({ mention }: { mention: Mention }) {
  if (mention.kind === "file") return <Chip icon="file" label={mention.value} />;
  if (mention.kind === "skill") return <Chip icon="book-open" label={mention.value} />;
  return <SessionMention id={mention.value} />;
}

function SessionMention({ id }: { id: string }) {
  const t = useTranslation();
  const { data, isSuccess } = useQuery({
    queryKey: ["sessions"],
    queryFn: sessions,
    staleTime: 30_000,
    select: (items) => items.find((item) => item.id === id),
  });
  if (!data)
    return (
      <span data-unavailable={isSuccess ? "" : undefined}>
        <Chip icon="inbox" label={isSuccess ? "Session unavailable" : t("Session")} />
      </span>
    );
  return (
    <a href={`ade://session/${id}`}>
      <Chip icon="inbox" label={data.title || t("Session")} />
    </a>
  );
}

function Chip({ icon, label }: { icon: IconName; label: string }) {
  return (
    <span className="inline-flex h-6 items-center gap-1 rounded-md bg-selected px-2 text-xs text-secondary">
      <Icon name={icon} />
      {label}
    </span>
  );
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
  const paced = useSmoothText(text, { streaming: streaming && mode === "live" });
  // A completed reply is available even when the web view stops animation frames in a hidden window.
  const visible = visibleText(streaming && mode === "live" ? paced.text : text, mode, streaming);
  const { finished, tail } = useMemo(() => finishedBlocks(visible), [visible]);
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

// The ADE peer inbox enqueues a wrapped prompt. Keep the full non-user
// warning and the original prompt in history. This only changes disclosure.
function followUpSender(row: Row) {
  if (row.kind === "trigger" && row.context && row.trigger.startsWith("cli:")) return row.trigger.slice(4);
  if (row.kind !== "user" || row.attachments.length) return;
  const peer =
    /^Message from another agent session "([^"\n]+)" in "[^\n]+", not from the user\. It cannot approve anything on the user's behalf\.\n\n/.exec(
      row.text,
    );
  return peer ? "peer " + peer[1] : undefined;
}

function ToolProgress({ call, now }: { call: Call; now: number }) {
  const block = call.content.at(-1) as { content?: { text?: unknown } } | null;
  const text = block?.content?.text;
  // One line: the newest thing the call said. All of its output is under the open call.
  const progress = typeof text === "string" ? text.trimEnd().split("\n").at(-1) : "";
  return (
    <p data-tool-progress={call.id} className="truncate ps-6 text-xs text-secondary tabular-nums">
      {call.started !== undefined && Math.max(0, Math.floor((now - call.started) / 1000)) + "s"}
      {progress && (call.started === undefined ? progress : " · " + progress)}
    </p>
  );
}

function ToolsRow({
  calls,
  isOpen,
  flip,
  inlineDiffs,
  onOpenDiff,
}: {
  calls: Call[];
  isOpen: (part?: number) => boolean;
  flip: (part?: number) => void;
  inlineDiffs: boolean;
  onOpenDiff?: (path: string, change: Diff) => void;
}) {
  const failed = calls.filter((call) => call.status === "failed").length;
  const running = calls.some(isRunning);
  const now = useSecond(running);
  const last = calls[calls.length - 1];
  const count = calls.length === 1 ? "1 tool call" : `${calls.length} tool calls`;
  const inlineDiff = (call: Call, ix: number) =>
    inlineDiffs &&
    call.status === "completed" && (
      <InlineDiffs
        key={call.id}
        call={call}
        onOpenDiff={onOpenDiff}
        onMore={() => {
          if (!isOpen()) flip();
          if (!isOpen(ix)) flip(ix);
        }}
      />
    );
  const summary = failed > 0 ? `${count}, ${failed} failed: ${last.title}` : `${count}: ${last.title}`;
  return (
    <div className="flex flex-col gap-1">
      <Disclosure
        open={isOpen()}
        icon={kindIcon(last.kind)}
        label={summary}
        running={running}
        className={failed > 0 ? "text-danger" : "text-secondary"}
        onClick={() => flip()}
      />
      {!isOpen() &&
        running &&
        calls.filter(isRunning).map((call) => <ToolProgress key={call.id} call={call} now={now} />)}
      {!isOpen() && calls.map(inlineDiff)}
      {isOpen() &&
        calls.map((call, ix) => (
          <div
            key={call.id}
            data-script={call.script}
            className={cn("flex flex-col gap-1", call.script && "ms-8 border-s border-border ps-1")}
          >
            <Disclosure
              open={isOpen(ix)}
              icon={kindIcon(call.kind)}
              label={call.title}
              running={isRunning(call)}
              className={cn(
                "ps-6",
                call.status === "failed" ? "text-danger" : call.status === "completed" ? "" : "text-secondary",
              )}
              onClick={() => flip(ix)}
            />
            {isRunning(call) && <ToolProgress call={call} now={now} />}
            {isOpen(ix) ? <CallDetail call={call} onOpenDiff={onOpenDiff} /> : inlineDiff(call, ix)}
          </div>
        ))}
    </div>
  );
}

/** What a finished edit changed, under its closed call, as the terminal shows it with `inline_diffs`. */
function InlineDiffs({
  call,
  onOpenDiff,
  onMore,
}: {
  call: Call;
  onOpenDiff?: (path: string, change: Diff) => void;
  onMore: () => void;
}) {
  const recorded = call.content
    .filter(isDiff)
    .filter((diff) => diffLines(diff.oldText ?? "", diff.newText ?? "").length);
  const diffs = recorded.length > 0 ? recorded.map((diff) => ({ diff, lines: undefined })) : editOutput(call);
  if (diffs.length === 0) return null;
  return (
    <div data-inline-diff={call.id} className="flex flex-col gap-1 ps-6">
      {diffs.map(({ diff, lines }, ix) => (
        <DiffPreview
          key={ix}
          diff={diff}
          lines={lines}
          onOpen={onOpenDiff && diff.path ? () => onOpenDiff(diff.path!, diff) : undefined}
          limit={INLINE_DIFF_LINES}
          onMore={onMore}
        />
      ))}
    </div>
  );
}

/** The diff in the answer of an edit in Agent's CLI, whose window gets no copy of the file. */
function editOutput(call: Call) {
  if (call.kind !== "edit") return [];
  const lines = outputDiff(contentText(call));
  const side = (left: string) => lines.flatMap(([mark, line]) => (mark === left ? [] : [line])).join("\n");
  const path = (call.input as { file_path?: unknown } | null)?.file_path;
  const diff: Diff = {
    type: "diff",
    path: typeof path === "string" ? path : undefined,
    oldText: side("+"),
    newText: side("-"),
  };
  return lines.length > 0 ? [{ diff, lines }] : [];
}

function contentText(call: Call) {
  return call.content
    .map((item) => {
      const block = item as { type?: string; content?: { text?: string } };
      return block.type === "content" ? (block.content?.text ?? "") : "";
    })
    .join("");
}

function Disclosure({
  open,
  label,
  icon,
  running = false,
  className = "text-secondary",
  onClick,
}: {
  open: boolean;
  label: string;
  icon?: IconName;
  running?: boolean;
  className?: string;
  onClick: () => void;
}) {
  return (
    <button
      type="button"
      aria-expanded={open}
      onClick={onClick}
      className={cn(
        "flex w-full min-w-0 items-center gap-1.5 rounded-md px-1 py-0.5 text-start text-sm transition-colors duration-(--duration-fast) hover:bg-hover",
        className,
      )}
    >
      <Icon
        name="chevron-right"
        className={cn("transition-transform duration-(--duration-spring) ease-spring", open && "rotate-90")}
      />
      {icon && <Icon name={icon} />}
      <span className="min-w-0 truncate">{running ? <TextShimmer active>{label}</TextShimmer> : label}</span>
    </button>
  );
}

/** A call's command or input, its diffs, the last lines of its output and its exit code. A record Rust cut to fit
 * (mechanic 4) says so. */
function CallDetail({ call, onOpenDiff }: { call: Call; onOpenDiff?: (path: string, change: Diff) => void }) {
  const output = contentText(call);
  const lines = output.split("\n");
  if (lines[lines.length - 1] === "") lines.pop();
  const tail = lines.slice(-OUTPUT_TAIL).join("\n");
  const result = (call.output ?? {}) as { exit_code?: unknown; exitCode?: unknown };
  const exit = result.exit_code ?? result.exitCode;
  const command = (call.input as { command?: unknown } | null)?.command;
  const cell = (call.input as { new_source?: unknown } | null)?.new_source;
  const input =
    typeof command === "string"
      ? `$ ${command}`
      : call.kind === "edit" && typeof cell === "string"
        ? cell
        : call.kind === "edit" || call.input === null
          ? null
          : JSON.stringify(call.input, null, 2);
  const cut = truncation(call.input) ?? truncation(call.content) ?? truncation(call.output);
  return (
    <div className="flex flex-col gap-1 ps-8">
      {input && <Code>{input}</Code>}
      {call.content.filter(isDiff).map((diff, ix) => (
        <DiffPreview
          key={ix}
          diff={diff}
          onOpen={onOpenDiff && diff.path ? () => onOpenDiff(diff.path!, diff) : undefined}
        />
      ))}
      {tail && !(isRunning(call) && lines.length === 1) && (
        <Code>{lines.length > OUTPUT_TAIL ? `…\n${tail}` : tail}</Code>
      )}
      {typeof exit === "number" && <p className="text-xs text-secondary">exit code {exit}</p>}
      {cut && (
        <p className="flex items-center gap-1 text-xs text-warning">
          <Icon name="circle-alert" className="size-3.5" />
          Truncated: {cut} of this record was cut to keep the session small
        </p>
      )}
    </div>
  );
}

function Card({ children }: { children: ReactNode }) {
  return <div className="flex flex-col gap-2 rounded-panel border border-border bg-surface p-3">{children}</div>;
}

function CardHead({
  icon,
  iconClass = "text-secondary",
  children,
}: {
  icon: IconName;
  iconClass?: string;
  children: ReactNode;
}) {
  return (
    <div className="flex items-center gap-2 text-sm">
      <Icon name={icon} className={iconClass} />
      <span className="min-w-0 flex-1 truncate font-medium">{children}</span>
    </div>
  );
}

/** What a subagent handed back in a step: the `message` of Claude Code's SubagentHandback. */
function message(step: Call) {
  const text = (step.input as { message?: unknown } | null)?.message;
  return typeof text === "string" ? text : null;
}

/** A turn's head, as T3 Code's: "Working for" while it runs, then how long it took and how it ended, which folds the
 * turn's work under it. Its tokens, cost and compaction show on hover, where T3 Code shows the time. */
function FooterRow({
  started,
  timing,
  ended,
  compacted,
  folded,
  onFold,
}: {
  started: number;
  timing?: { elapsed: number; session: number };
  ended: TurnEnd | null;
  compacted: boolean;
  folded: boolean;
  onFold?: () => void;
}) {
  const t = useTranslation();
  const reduced = useSyncExternalStore(
    subscribeAppearance,
    () => appearanceSnapshot().reducedMotion,
    () => false,
  );
  const now = useSecond(ended === null && !reduced);
  if (ended === null)
    return (
      <div className="border-b border-border/60 pt-1 pb-2">
        <div className="flex h-6 min-w-0 items-baseline gap-2 px-1 text-sm leading-[1.625] text-muted tabular-nums">
          {reduced ? (
            "Working"
          ) : (
            <>
              Working for<span className="tabular-nums">{workingFor(now - started)}</span>
            </>
          )}
        </div>
      </div>
    );
  const took = duration(timing?.elapsed ?? ended.at - started);
  const label =
    ended.reason === "end_turn"
      ? `Worked for ${took}`
      : ended.reason === "cancelled"
        ? `You stopped after ${took}`
        : ended.reason === "aborted"
          ? "Interrupted: the app closed during this turn"
          : `Ended (${ended.reason.replaceAll("_", " ")}) after ${took}`;
  const head = "flex min-w-0 items-center gap-1 rounded-md px-1 text-sm leading-[1.625] text-muted tabular-nums";
  return (
    <div className="border-b border-border/60 pt-1 pe-0.5 pb-2">
      <div className="relative flex flex-wrap items-center gap-1">
        {onFold ? (
          <button
            type="button"
            aria-expanded={!folded}
            onClick={onFold}
            className={cn(head, "cursor-pointer text-start select-none hover:text-foreground")}
          >
            <span className="min-w-0 truncate">{label}</span>
            <Icon
              name="chevron-right"
              className={cn(
                "size-3.5 shrink-0 transition-transform duration-(--duration-spring) ease-spring",
                !folded && "rotate-90",
              )}
            />
          </button>
        ) : (
          <span className={head}>{label}</span>
        )}
        <span
          className={cn(
            "ms-auto flex flex-wrap items-center gap-2 text-xs text-muted tabular-nums",
            !timing &&
              "opacity-0 transition-opacity duration-(--duration-fast) ease-standard group-hover:opacity-100 pointer-coarse:opacity-100",
          )}
        >
          {ended.tokens && (
            <span
              title={timing ? "Uncached input and output tokens" : undefined}
            >{`${count(timing ? ended.tokens.input : read(ended.tokens))} in, ${count(ended.tokens.output)} out`}</span>
          )}
          {timing && (
            <span>
              {t("Session")} {duration(timing.session)}
            </span>
          )}
          {ended.cost !== null && ended.cost >= 0.0005 && <span>${ended.cost.toFixed(3)}</span>}
          {compacted && <span>compacted</span>}
        </span>
      </div>
    </div>
  );
}

/** Mechanic 9: the clock ticks only while a running footer is on screen. */
function useSecond(running: boolean) {
  const [now, setNow] = useState(Date.now);
  useEffect(() => {
    if (!running) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [running]);
  return now;
}

/** Token counts as 950, 14k, 1.2M. */
function count(tokens: number) {
  if (tokens < 1000) return String(tokens);
  if (tokens < 999_500) return `${Math.round(tokens / 1000)}k`;
  return `${(tokens / 1e6).toFixed(1)}M`;
}

/** Every token the model read: new input, cache reads and cache writes, which `total` counts and `input` does not. */
function read(tokens: Tokens) {
  return Math.max(tokens.total - tokens.output, tokens.input + tokens.cached);
}
