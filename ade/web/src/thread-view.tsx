import { ContextMenuPanel, ContextMenuRoot, useContextMenu, type ContextMenuItem } from "@rokartur/ui/context-menu";
import { completeMarkdown } from "@rokartur/ui/markdown";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { useSmoothText } from "@rokartur/ui/streaming";
import { TextShimmer } from "@rokartur/ui/text-shimmer";
import { useVirtualizer } from "@tanstack/react-virtual";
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
import { type Tokens } from "./ipc";
import { MediaAttachment, MediaImage } from "./media-view";
import { linkedSessionOfCall } from "./linked-hosts-call";
import { pageOfCall } from "./page-view";
import { LinkedSessionCard } from "./linked-hosts-call-card";
import { PageCard } from "./page-view-card";
import { readAloud } from "./read-aloud";
import { ReadAloudButton } from "./read-aloud-bar";
import { findMatches, mentions, promptComments, type Call, type Mention, type Row, type TurnEnd } from "./thread";
import { clickTarget, linkMenu, webUrl } from "./transcript-links";
import { TranscriptMarkdown, type MarkdownOptions } from "./transcript-markdown";
import {
  CITATION_MAX,
  citationOf,
  feedbackPlaces,
  finalReplies,
  FOLD_FINISHED_TURNS,
  forkTurns,
  isCurrent,
  isRunning,
  lastTurnError,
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
import { pickSelection, SelectionToolbar, selectionText, type Picked } from "./transcript-selection";
import { transcriptPreferences, useDevicePreferences } from "./settings-store";
import { duration, TurnErrorBanner, workingFor } from "./transcript-status";
import { widgetOfCall } from "./widgets-call";
import { WidgetCallCard } from "./widgets-card";

export type { Citation, ForkRequest, TranscriptSettings } from "./transcript-model";

const FOLD_AFTER = 12;
const FOLDED_LINES = 8;
const OUTPUT_TAIL = 40;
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

const McpAppFrame = lazy(async () => ({ default: (await import("./mcp-app-frame")).McpAppFrame }));

/** What the window's commands call on the thread shown: `chat.find`, `thread.previousTurn`, `thread.nextTurn`,
 * `chat.citeSelection`, and a citation chip's way back to its source. */
export type ThreadViewHandle = {
  find(): void;
  previousTurn(): void;
  nextTurn(): void;
  /** Cites the selection in a reply; false when there is none to cite. */
  citeSelection(): boolean;
  /** Scrolls row `id` into view and marks it; false when the thread does not show it. */
  reveal(id: number): boolean;
};

type Props = {
  openBrowser?: (url: string) => void;
  session: string;
  rows: Row[];
  /** The session is streaming: its last text row reveals at a steady pace. */
  live: boolean;
  onLink: (url: string) => void;
  /** "Edit as a new prompt"; without it prompts offer no edit. */
  onEditPrompt?: (text: string) => void;
  /** "Rewind to here" on the `nth` current prompt; without it prompts offer no rewind. */
  onRewind?: (nth: number, prompt: string) => void;
  ref?: Ref<ThreadViewHandle>;
  settings?: TranscriptSettings;
  /** "Fork from this response" and, in "More actions", "Fork from here with a summary". */
  onFork?: (fork: ForkRequest) => void;
  /** The agent can summarize the history a fork takes: only then does "More actions" offer "Fork from here with a
   * summary". */
  canSummarizeFork?: boolean;
  /** Cite in the selection bar; false when the composer took no citation, which keeps the selection. */
  onCite?: (citation: Citation) => boolean | void;
  /** "Ask in side chat" in the selection bar: a side chat with the quote in its draft, sent by nobody. */
  onAskInSideChat?: (citation: Citation) => void;
  /** "Reply to this response": the reply quoted in the composer. */
  onReply?: (citation: Citation) => void;
  /** "Retry" on the error that ended the last turn: its prompt, sent again, and that prompt's `nth`. */
  onRetry?: (prompt: string, nth: number, attachments: string[]) => void;
  /** "Open diff" on a file a call changed. */
  onOpenDiff?: (path: string, change: Diff) => void;
  /** The session's stored records are read. Rows empty then are a new thread's, whose first prompt is held at the top
   * as any later one; rows empty before are only not read yet, and the history that comes holds nothing. */
  loaded?: boolean;
};

/** Errors closed with "Dismiss error" stay closed for this window, by session and row. */
const dismissedErrors = new Set<string>();

/** A session's transcript: a virtualized list that follows new output while it is scrolled to the end. */
export function ThreadView(props: Props) {
  const { session, openBrowser, rows, live, onLink, onRewind, onEditPrompt, ref, loaded = false } = props;
  const settings = { ...transcriptPreferences(useDevicePreferences()), ...props.settings };
  const { onFork, canSummarizeFork = false, onCite, onAskInSideChat, onReply, onRetry, onOpenDiff } = props;
  const toolCalls = settings.toolCalls ?? TRANSCRIPT_DEFAULTS.toolCalls;
  const wordWrap = settings.wordWrap ?? TRANSCRIPT_DEFAULTS.wordWrap;
  const math = settings.math ?? TRANSCRIPT_DEFAULTS.math;
  const markdown = useMemo<MarkdownOptions>(() => ({ wordWrap, math }), [wordWrap, math]);
  const scroller = useRef<HTMLDivElement>(null);
  const following = useRef(true);
  const [behind, setBehind] = useState(false);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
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
    if (!FOLD_FINISHED_TURNS) return flipped;
    const ids = new Set<number>();
    for (const row of rows) if (row.kind === "footer" && row.ended !== null && !flipped.has(row.id)) ids.add(row.id);
    return ids;
  }, [rows, flipped, toolCalls]);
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
  const final = useMemo(() => finalReplies(rows, running), [rows, running]);
  const matches = useMemo(() => (find ? findMatches(list, find.query) : []), [list, find?.query]);
  const current = find ? matches[find.at] : undefined;
  const virtual = useVirtualizer({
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
    following.current = false;
    setBehind(false);
    setAnchor({ id: prompt, held: true });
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
    setOpen((open) =>
      open.has(String(list[current.row].id)) ? open : new Set(open).add(String(list[current.row].id)),
    );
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
  const showRow = (ix: number) => {
    following.current = false;
    letGo();
    virtual.scrollToIndex(ix, { align: "start" });
  };
  const toEnd = () => {
    following.current = true;
    setBehind(false);
    // Without the room under a held prompt the end is where the next frame pins it.
    if (anchored.current) setAnchor(null);
    else scroller.current!.scrollTop = scroller.current!.scrollHeight;
  };

  // CHAT-60: the turns, and the row at the top of the view they step from.
  const starts = useMemo(() => turnStarts(list), [list]);
  const top = virtual.range?.startIndex ?? 0;
  const bottom = virtual.range?.endIndex ?? top;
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
    const update = () => {
      cancelAnimationFrame(frame);
      frame = requestAnimationFrame(() => {
        const element = scroller.current;
        const next = element && !pressing.current ? pickSelection(element) : null;
        setPicked(next && next.text !== dismissedSelection.current ? next : null);
      });
    };
    const release = () => {
      if (!pressing.current) return;
      pressing.current = false;
      update();
    };
    reselect.current = update;
    document.addEventListener("selectionchange", update);
    document.addEventListener("pointerup", release);
    return () => {
      cancelAnimationFrame(frame);
      document.removeEventListener("selectionchange", update);
      document.removeEventListener("pointerup", release);
    };
  }, []);
  const pickedAt = picked && picked.index < list.length ? sourceOf(shown, picked.index) : -1;
  const pickedRow = pickedAt >= 0 ? rows[pickedAt] : undefined;
  const quote = (text: string) => citationOf(session, rows, pickedAt, text);
  const citable = pickedRow !== undefined && isCurrent(pickedRow);
  const cite = () => {
    if (!picked || !onCite || !citable || picked.text.length > CITATION_MAX) return false;
    if (onCite(quote(picked.text)) === false) return false;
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
    previousTurn: () => stepTo(-1),
    nextTurn: () => stepTo(1),
    citeSelection: cite,
    reveal,
  };
  useImperativeHandle(
    ref,
    () => ({
      find: () => api.current.find(),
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
    const link = (event.target as HTMLElement).closest("a[href]");
    if (!link) return;
    event.preventDefault();
    const target = clickTarget(link.getAttribute("href")!);
    if (target !== null) onLink(target);
  };
  // CHAT-50: the menu of the web link last right-clicked.
  const [menuHref, setMenuHref] = useState<string | null>(null);
  const linkItems: ContextMenuItem[] = menuHref
    ? linkMenu(menuHref, openBrowser !== undefined).map(({ action, label }) => ({
        id: action,
        label,
        onSelect: () => {
          const url = webUrl(menuHref);
          if (action === "open-in-browser") openBrowser?.(url);
          else if (action === "open-external") onLink(url);
          else void navigator.clipboard.writeText(url);
        },
      }))
    : [];

  // CHAT-62: the error that ended the last turn, until it is dismissed.
  const [, setDismissals] = useState(0);
  const error = lastTurnError(rows);
  const showError = error !== null && !dismissedErrors.has(`${session}:${error.id}`);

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
        onLinkMenu={setMenuHref}
        onKeyDown={(event) => {
          if (event.key.toLowerCase() !== "f" || !(mac ? event.metaKey : event.ctrlKey) || event.shiftKey) return;
          event.preventDefault();
          openFind();
        }}
      >
        <div
          ref={scroller}
          role="log"
          aria-label="Thread"
          aria-busy={live}
          // Focusable, so a click in the thread gives it the keys: the arrows scroll it and mod+f finds in it.
          tabIndex={0}
          className="h-full overflow-y-auto"
          // Only the user stops the follow: the list moves its own scrollTop when a row above the view measures other
          // than its estimate, which on a slow machine left the follow off before the thread reached its end.
          onWheel={(event) => {
            letGo();
            if (event.deltaY < 0) following.current = false;
          }}
          onTouchMove={() => {
            letGo();
            following.current = false;
          }}
          onKeyDown={(event) => {
            if (["ArrowUp", "ArrowDown", "PageUp", "PageDown", "Home", "End", " "].includes(event.key)) letGo();
            if (["ArrowUp", "PageUp", "Home"].includes(event.key)) following.current = false;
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
              following.current = false;
            }
          }}
          onScroll={(event) => {
            const element = event.currentTarget;
            // The end of the rows, above the room a held prompt keeps under them.
            const atEnd =
              element.scrollHeight - roomRef.current - element.scrollTop - element.clientHeight < FOLLOW_SLACK;
            const held = anchored.current?.held ?? false;
            if (atEnd && !held) {
              following.current = true;
              if (anchored.current) setAnchor(null);
            }
            setBehind(!atEnd && !held);
            if (picked) reselect.current();
          }}
          // A formula copies as its TeX.
          onCopy={(event) => {
            const selection = document.getSelection();
            if (!selection?.rangeCount) return;
            const fragment = selection.getRangeAt(0).cloneContents();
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
                  ref={virtual.measureElement}
                  className="absolute top-0 left-0 w-full px-3 sm:px-12"
                  style={{ transform: `translateY(${item.start}px)` }}
                >
                  <div
                    className={cn(
                      "group relative mx-auto w-full max-w-[46rem] rounded-lg transition-[background-color] duration-500",
                      rowPad(row, actions !== null),
                      flash === row.id && "bg-surface-muted",
                    )}
                  >
                    <RowView
                      session={session}
                      openBrowser={openBrowser}
                      row={row}
                      questionPending={row.kind === "question" && row.answer === null && at >= running}
                      streaming={item.index === streamed}
                      streamingMode={streamingMode}
                      markdown={markdown}
                      openKeys={keysOf(open, row.id)}
                      toggle={toggle}
                      folded={folded.has(row.id)}
                      onFold={toolCalls === "zen" ? undefined : fold}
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
        </div>
        <TurnRail
          list={list}
          starts={starts}
          top={top}
          bottom={bottom}
          gutter={gutter}
          frame={{ top: -viewport.top, height: window.innerHeight }}
          onPick={showRow}
        />
        {showError && (
          <TurnErrorBanner
            text={error.text}
            onDismiss={() => {
              dismissedErrors.add(`${session}:${error.id}`);
              setDismissals((count) => count + 1);
            }}
          />
        )}
        {find && (
          <FindBar
            label="Find in thread"
            inputRef={findInput}
            query={find.query}
            count={find.query === "" ? "" : matches.length === 0 ? "No matches" : `${find.at + 1} of ${matches.length}`}
            onQuery={(query) => setFind({ query, at: 0 })}
            onStep={stepFind}
            onClose={closeFind}
          />
        )}
        {behind && !anchor?.held && (
          <button
            type="button"
            onClick={toEnd}
            className="absolute bottom-3 left-1/2 flex -translate-x-1/2 items-center gap-1 rounded-full border border-border bg-surface px-3 py-1 text-xs shadow-sm"
          >
            <Icon name="arrow-down" />
            Scroll to bottom
          </button>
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
              aria-label="More actions"
              title="More actions"
              className="flex size-6 items-center justify-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground"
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
  onLinkMenu: (href: string) => void;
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
        onLinkMenu(href);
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
  return (
    <div
      data-find-ignore=""
      className={cn(
        "flex items-center text-xs tabular-nums opacity-0 transition-opacity duration-200 group-hover:opacity-100 focus-within:opacity-100 pointer-coarse:opacity-100",
        side === "end" ? "ms-auto mt-1 w-full max-w-[80%] justify-end gap-0.5 pe-1" : "mt-1.5 gap-2 px-1",
      )}
    >
      {at !== undefined && <span className="px-1 text-muted">{clock(at)}</span>}
      {children}
    </div>
  );
}

/** When a prompt was sent, as T3 Code stamps its rows: the time on its day, "yesterday at" it, or after the date. */
function clock(at: number, now = Date.now()) {
  const date = new Date(at);
  const time = date.toLocaleTimeString(undefined, { hour: "numeric", minute: "2-digit" });
  const day = (when: Date) => Math.floor((when.getTime() - when.getTimezoneOffset() * 60_000) / 86_400_000);
  const today = new Date(now);
  const days = day(today) - day(date);
  if (days <= 0) return time;
  if (days === 1) return `yesterday at ${time}`;
  const year = date.getFullYear() === today.getFullYear() ? {} : { year: "numeric" as const };
  return `${date.toLocaleDateString(undefined, { ...year, month: "numeric", day: "numeric" })} ${time}`;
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
      className="flex size-6 items-center justify-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground"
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
        gutter < 48 && "opacity-0 transition-opacity duration-150 hover:opacity-100 focus-within:opacity-100",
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
                    "h-0.5 w-6 origin-left scale-x-[0.333] rounded-full transition-transform duration-150 group-hover/tick:scale-x-100",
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
        "absolute left-1 z-10 flex size-5 -translate-x-1/2 items-center justify-center rounded-md text-foreground/90 opacity-0 transition-opacity duration-150 hover:bg-surface-muted hover:opacity-100 focus-visible:opacity-100 disabled:text-muted",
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

type RowProps = Pick<Props, "session" | "openBrowser" | "onOpenDiff"> & {
  row: Row;
  streaming: boolean;
  streamingMode: StreamingMode;
  markdown: MarkdownOptions;
  openKeys: string;
  questionPending: boolean;
  toggle: (key: string) => void;
  folded: boolean;
  onFold?: (id: number) => void;
  onRetry?: () => void;
};

/** The screen-reader heading T3 Code gives each message, outside the text find and copy read. */
function Author({ children }: { children: string }) {
  return (
    <h3 data-find-ignore="" className="sr-only">
      {children}
    </h3>
  );
}

const RowView = memo(function RowView({
  session,
  openBrowser,
  row,
  streaming,
  streamingMode,
  markdown,
  openKeys,
  questionPending,
  toggle,
  folded,
  onFold,
  onOpenDiff,
  onRetry,
}: RowProps) {
  const isOpen = (part?: number) =>
    openKeys.split(" ").includes(part === undefined ? `${row.id}` : `${row.id}:${part}`);
  const flip = (part?: number) => toggle(part === undefined ? `${row.id}` : `${row.id}:${part}`);
  switch (row.kind) {
    case "user":
      return (
        <>
          <Author>You</Author>
          <UserRow text={row.text} attachments={row.attachments} open={isOpen()} onFold={() => flip()} />
        </>
      );
    case "text":
      return (
        <>
          <Author>Agent</Author>
          <TextRow text={row.text} streaming={streaming} mode={streamingMode} markdown={markdown} />
        </>
      );
    case "sent":
      return (
        <>
          <Author>Agent</Author>
          <div data-cite-source="" className="transcript-markdown px-1 py-0.5">
            <TranscriptMarkdown text={row.text} options={markdown} />
          </div>
        </>
      );
    case "thought":
      return (
        <div>
          <Disclosure open={isOpen()} label="Thinking" onClick={() => flip()} />
          {isOpen() && <p className="ps-5 text-[13px] whitespace-pre-wrap text-secondary">{row.text}</p>}
        </div>
      );
    case "image":
      return <MediaImage src={`data:${row.mime};base64,${row.data}`} />;
    case "tools":
      // A Page the agent sent, or a Home Screen widget it set, is a result, not work: its card stays where a fold or
      // the mode hides its call.
      return (
        <>
          {row.calls.length > 0 && <ToolsRow calls={row.calls} isOpen={isOpen} flip={flip} onOpenDiff={onOpenDiff} />}
          {[...row.calls, ...(row.cards ?? [])].map((call) => {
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
        <iframe title="Agent frame" sandbox="" srcDoc={row.html} className="h-[360px] w-full rounded-lg border-0" />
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
        <div className="flex items-center gap-2 text-[13px] text-secondary">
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
          <div className="flex items-center gap-2 text-[13px]">
            <Icon name="github" className="text-secondary" />
            <span className="min-w-0 flex-1">
              The agent asks to link {noun} #{row.number} to this session
            </span>
            <span className="text-secondary">
              {row.answer === null ? "not answered" : row.answer ? "Linked" : "Dismissed"}
            </span>
          </div>
        </Card>
      );
    }
    case "gate":
      return (
        <Card>
          <CardHead icon="triangle-alert" iconClass="text-warning">
            Needs your decision: answer in the composer
          </CardHead>
          <div className="transcript-markdown">
            <TranscriptMarkdown text={row.text} options={markdown} />
          </div>
        </Card>
      );
    case "subagent": {
      const status = row.call.status === "failed" ? "failed" : row.call.status === "completed" ? "done" : "running";
      const steps = row.steps.length === 1 ? "1 step" : `${row.steps.length} steps`;
      const report = row.steps.map(message).findLast((text) => text !== null);
      return (
        <Card>
          <CardHead icon="bot">{row.call.title}</CardHead>
          <p className={cn("text-xs", status === "failed" ? "text-danger" : "text-secondary")}>
            Subagent, {steps}, {status}
          </p>
          {report && <p className="text-[13px] text-secondary">{report}</p>}
        </Card>
      );
    }
    case "plan":
      return (
        <Card>
          <div data-cite-source="" className="flex flex-col gap-2">
            <p className="text-[13px] font-medium">Tasks</p>
            {row.entries.map((entry, ix) => (
              <div key={ix} className="flex items-center gap-2 text-[13px]">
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
                      ? "text-success"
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
      return (
        <Card>
          <CardHead icon="triangle-alert" iconClass="text-warning">
            {row.title}
          </CardHead>
          <ToolPreview tool={row.tool} />
          <p className="text-xs text-secondary">{row.answer ?? "not answered"}</p>
        </Card>
      );
    case "question":
      if (questionPending)
        return (
          <div className="flex items-center gap-2.5 px-1.5 py-0.5 text-sm">
            <Icon name="message-circle" className="size-4 shrink-0 text-secondary" />
            Input requested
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
    case "divider":
      return (
        <div role="separator" className="flex items-center gap-3 text-xs text-secondary">
          <span className="h-px flex-1 bg-border" />
          {row.text}
          <span className="h-px flex-1 bg-border" />
        </div>
      );
    case "note":
      return <p className="text-[13px] text-secondary">{row.text}</p>;
    case "banner":
      // T3 Code's activity row of a provider error: its title and time, the message under them.
      return (
        <section role="alert" aria-label="Activity" className="px-0.5 py-0.5">
          <div className="flex min-h-6 items-start gap-1.5 text-sm leading-[1.625]">
            <span className="flex size-6 shrink-0 items-center justify-center">
              <Icon
                name={row.rateLimit ? "triangle-alert" : "circle-alert"}
                className={cn("size-4", row.rateLimit ? "text-warning" : "text-danger")}
              />
            </span>
            <span className={cn("min-w-0 flex-1 font-medium", row.rateLimit ? "text-warning" : "text-danger")}>
              {row.rateLimit ? "Rate limited" : "Provider error"}
            </span>
            {onRetry && (
              <button
                type="button"
                onClick={onRetry}
                className="flex h-6 shrink-0 items-center gap-1 rounded-md px-2 text-xs text-foreground hover:bg-surface-muted"
              >
                <Icon name="refresh-cw" className="size-3.5" />
                Retry
              </button>
            )}
            {row.at !== undefined && (
              <span className="shrink-0 pt-0.5 text-xs text-muted tabular-nums">{clock(row.at)}</span>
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
          ended={row.ended}
          compacted={row.compacted}
          folded={folded}
          onFold={onFold && (() => onFold(row.id))}
        />
      );
  }
});

function UserRow({
  text,
  attachments,
  open,
  onFold,
}: {
  text: string;
  attachments: string[];
  open: boolean;
  onFold: () => void;
}) {
  const lines = text.split("\n");
  const long = lines.length > FOLD_AFTER;
  const comments = promptComments(text);
  const chips = mentions(text);
  return (
    <div className="flex flex-col items-end gap-1">
      <div className="relative max-w-[80%] min-w-0 rounded-2xl bg-(--transcript-message-surface) p-3 text-sm leading-[1.625] [overflow-wrap:anywhere] text-foreground">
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
              <button type="button" onClick={onFold} className="pt-1 text-xs text-secondary">
                {open ? "Show less" : "Show more"}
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
          {attachments.map((path) => (
            <MediaAttachment key={path} path={path} />
          ))}
        </div>
      )}
    </div>
  );
}

function MentionChip({ mention }: { mention: Mention }) {
  if (mention.kind === "file") return <Chip icon="file" label={mention.value} />;
  if (mention.kind === "skill") return <Chip icon="book-open" label={mention.value} />;
  return (
    <a href={`ade://session/${mention.value}`}>
      <Chip icon="inbox" label="Session" />
    </a>
  );
}

function Chip({ icon, label }: { icon: IconName; label: string }) {
  return (
    <span className="inline-flex h-7 items-center gap-1 rounded-full border border-border px-2 text-xs text-secondary">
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
  // A completed reply is available even when CEF throttles animation frames in a background window.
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
        text={streaming ? completeMarkdown(tail) : tail}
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

function ToolsRow({
  calls,
  isOpen,
  flip,
  onOpenDiff,
}: {
  calls: Call[];
  isOpen: (part?: number) => boolean;
  flip: (part?: number) => void;
  onOpenDiff?: (path: string, change: Diff) => void;
}) {
  const failed = calls.filter((call) => call.status === "failed").length;
  const running = calls.some(isRunning);
  const last = calls[calls.length - 1];
  const count = calls.length === 1 ? "1 tool call" : `${calls.length} tool calls`;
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
      {isOpen() &&
        calls.map((call, ix) => (
          <div key={call.id} className="flex flex-col gap-1">
            <Disclosure
              open={isOpen(ix)}
              icon={kindIcon(call.kind)}
              label={call.title}
              running={isRunning(call)}
              className={cn(
                "ps-5",
                call.status === "failed" ? "text-danger" : call.status === "completed" ? "" : "text-secondary",
              )}
              onClick={() => flip(ix)}
            />
            {isOpen(ix) && <CallDetail call={call} onOpenDiff={onOpenDiff} />}
          </div>
        ))}
    </div>
  );
}

function kindIcon(kind: string): IconName {
  const icons: { [kind: string]: IconName } = {
    read: "file-text",
    edit: "replace",
    delete: "delete",
    move: "arrow-right",
    search: "search",
    execute: "square-terminal",
    fetch: "globe",
    think: "bot",
  };
  return icons[kind] ?? "settings-2";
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
      className={cn("flex w-full min-w-0 items-center gap-1.5 text-start text-[13px]", className)}
    >
      <Icon name="chevron-right" className={cn("transition-transform", open && "rotate-90")} />
      {icon && <Icon name={icon} />}
      <span className="min-w-0 truncate">{running ? <TextShimmer active>{label}</TextShimmer> : label}</span>
    </button>
  );
}

/** A call's command or input, its diffs, the last lines of its output and its exit code. A record Rust cut to fit
 * (mechanic 4) says so. */
function CallDetail({ call, onOpenDiff }: { call: Call; onOpenDiff?: (path: string, change: Diff) => void }) {
  const output = call.content
    .map((item) => {
      const block = item as { type?: string; content?: { text?: string } };
      return block.type === "content" ? (block.content?.text ?? "") : "";
    })
    .join("");
  const lines = output.split("\n");
  if (lines[lines.length - 1] === "") lines.pop();
  const tail = lines.slice(-OUTPUT_TAIL).join("\n");
  const result = (call.output ?? {}) as { exit_code?: unknown; exitCode?: unknown };
  const exit = result.exit_code ?? result.exitCode;
  const command = (call.input as { command?: unknown } | null)?.command;
  const input =
    typeof command === "string"
      ? `$ ${command}`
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
      {tail && <Code>{lines.length > OUTPUT_TAIL ? `…\n${tail}` : tail}</Code>}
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

function isDiff(item: unknown): item is Diff {
  return (item as { type?: string }).type === "diff";
}

/** What a permission request is about: the command it runs or the diffs it makes. */
function ToolPreview({ tool }: { tool: unknown }) {
  const { content, rawInput } = (tool ?? {}) as { content?: unknown[]; rawInput?: { command?: unknown } };
  const command = rawInput?.command;
  return (
    <>
      {typeof command === "string" && <Code>{`$ ${command}`}</Code>}
      {(content ?? []).filter(isDiff).map((diff, ix) => (
        <DiffPreview key={ix} diff={diff} />
      ))}
    </>
  );
}

function Code({ children }: { children: string }) {
  return (
    <pre className="overflow-x-auto rounded-md bg-surface-muted p-2 font-mono text-xs whitespace-pre-wrap">
      {children}
    </pre>
  );
}

function Card({ children }: { children: ReactNode }) {
  return <div className="flex flex-col gap-2 rounded-xl border border-border bg-surface p-3">{children}</div>;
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
    <div className="flex items-center gap-2 text-[13px]">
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
  ended,
  compacted,
  folded,
  onFold,
}: {
  started: number;
  ended: TurnEnd | null;
  compacted: boolean;
  folded: boolean;
  onFold?: () => void;
}) {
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
  const took = duration(ended.at - started);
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
      <div className="relative flex items-center gap-1">
        {onFold ? (
          <button
            type="button"
            aria-expanded={!folded}
            onClick={onFold}
            className={cn(head, "cursor-pointer text-start select-none hover:text-foreground")}
          >
            <span className="min-w-0 truncate">{label}</span>
            <Icon name={folded ? "chevron-right" : "chevron-down"} className="size-3.5 shrink-0" />
          </button>
        ) : (
          <span className={head}>{label}</span>
        )}
        <span className="ms-auto flex shrink-0 items-center gap-2 text-xs text-muted tabular-nums opacity-0 transition-opacity duration-200 group-hover:opacity-100 pointer-coarse:opacity-100">
          {ended.tokens && <span>{`${count(read(ended.tokens))} in, ${count(ended.tokens.output)} out`}</span>}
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
