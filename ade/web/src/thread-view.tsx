import { completeMarkdown, Markdown } from "@rokartur/ui/markdown";
import { useSmoothText } from "@rokartur/ui/streaming";
import { TextShimmer } from "@rokartur/ui/text-shimmer";
import { useQuery } from "@tanstack/react-query";
import { defaultRangeExtractor, useVirtualizer } from "@tanstack/react-virtual";
import { cn } from "cn";
import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import type { IconName } from "../icons";
import { FindBar } from "./find-bar";
import { Icon, IconButton } from "./icon";
import { attachmentPreview, type Tokens } from "./ipc";
import {
  diffLines,
  findMatches,
  mentions,
  promptComments,
  rowText,
  type Call,
  type Mention,
  type Row,
  type TurnEnd,
} from "./thread";

import { useReadAloud } from "./use-read-aloud";

const FOLD_AFTER = 12;
const FOLDED_LINES = 8;
const OUTPUT_TAIL = 40;
/** From the end, within which the list keeps following new output. */
const FOLLOW_SLACK = 32;
const mac = navigator.userAgent.includes("Mac");

type Props = {
  rows: Row[];
  /** The session is streaming: its last text row reveals at a steady pace. */
  live: boolean;
  onLink: (url: string) => void;
  /** "Rewind to here" on the `nth` prompt shown; without it prompts offer no rewind. */
  onRewind?: (nth: number) => void;
  onFork?: (turns: number, quote: string | null) => Promise<void>;
  waiting?: string | null;
  onSideChat?: (turns: number, quote: string) => Promise<void>;
  onEditPrompt?: (text: string) => void;
  onQuote?: (text: string, comment?: string) => void;
};

/** A session's transcript: a virtualized list that follows new output while it is scrolled to the end. */
export function ThreadView({
  rows,
  live,
  onLink,
  onRewind,
  onEditPrompt,
  onQuote,
  onSideChat,
  onFork,
  waiting,
}: Props) {
  const speech = useReadAloud();
  const [actionError, setActionError] = useState("");
  const fork = (index: number, quote: string | null) => {
    window.getSelection()?.removeAllRanges();
    setSelection(null);
    setActionError("");
    void onFork?.(promptsBefore(rows, index + 1), quote).catch((error) => setActionError(String(error)));
  };
  const scroller = useRef<HTMLDivElement>(null);
  const [selection, setSelection] = useState<{ row: number; text: string } | null>(null);
  const [comment, setComment] = useState<{ row: number; quote: string; note: string } | null>(null);
  useEffect(() => {
    const changed = () => {
      const range = window.getSelection();
      const ancestor =
        range?.rangeCount === 1 && !range.isCollapsed ? range.getRangeAt(0).commonAncestorContainer : null;
      const element = ancestor instanceof Element ? ancestor : ancestor?.parentElement;
      const reply = element?.closest<HTMLElement>("[data-reply]");
      const text = reply && scroller.current?.contains(reply) ? range!.toString().trim() : "";
      setSelection(text && reply ? { row: Number(reply.dataset.reply), text } : null);
    };
    document.addEventListener("selectionchange", changed);
    return () => document.removeEventListener("selectionchange", changed);
  }, []);
  const following = useRef(true);
  const holdingDisclosure = useRef(false);
  const [behind, setBehind] = useState(false);
  const [open, setOpen] = useState<ReadonlySet<string>>(new Set());
  const [find, setFind] = useState<{ query: string; at: number } | null>(null);
  const findInput = useRef<HTMLInputElement>(null);
  const matches = useMemo(() => (find ? findMatches(rows, find.query) : []), [rows, find?.query]);
  const current = find ? matches[find.at] : undefined;
  const lastHtml = useMemo(() => rows.findLastIndex((row) => row.kind === "html"), [rows]);
  const [closedPlayer, setClosedPlayer] = useState<number | null>(null);
  const list = useVirtualizer({
    count: rows.length,
    getScrollElement: () => scroller.current,
    estimateSize: () => 64,
    getItemKey: (ix) => rows[ix].id,
    rangeExtractor: useCallback(
      (range: Parameters<typeof defaultRangeExtractor>[0]) => {
        const visible = defaultRangeExtractor(range);
        // Keep the frame mounted as its row moves from the transcript into the player.
        return lastHtml >= 0 && lastHtml < visible[0] ? [lastHtml, ...visible] : visible;
      },
      [lastHtml],
    ),
    overscan: 6,
    paddingStart: 16,
  });
  // Mechanic 10: a row opened or closed keeps its trigger where it was, so the follow stops; it resumes at the end.
  const toggle = useCallback((key: string) => {
    holdingDisclosure.current = true;
    following.current = false;
    setOpen((open) => {
      const next = new Set(open);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  }, []);
  const streamed = live ? findLastText(rows) : -1;

  // At the next frame, not in the commit: a read of scrollHeight after each commit forced a layout per view per
  // commit, 11% of the main thread with 8 sessions streaming. In one frame's callbacks only the first read lays out.
  const pinning = useRef(0);
  useLayoutEffect(() => {
    if (!following.current || pinning.current) return;
    pinning.current = requestAnimationFrame(() => {
      pinning.current = 0;
      const element = scroller.current;
      if (element && following.current) element.scrollTop = element.scrollHeight;
    });
  });
  useEffect(() => () => cancelAnimationFrame(pinning.current), []);

  // The match shown: its row opens, so the match is drawn, and comes into view.
  useEffect(() => {
    if (!current) return;
    following.current = false;
    setOpen((open) =>
      open.has(String(rows[current.row].id)) ? open : new Set(open).add(String(rows[current.row].id)),
    );
    list.scrollToIndex(current.row, { align: "center" });
    // Only a step to another match scrolls, not a streamed row.
  }, [current?.row, current?.nth]);

  // Painted after every render: the rows on screen change with each scroll and each streamed chunk.
  useEffect(() => {
    if (!find) return;
    paintMatches(scroller.current!, find.query, current);
  });
  const finding = find !== null;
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
    list.scrollToIndex(ix, { align: "start" });
  };
  const toEnd = () => {
    holdingDisclosure.current = false;
    following.current = true;
    setBehind(false);
    scroller.current!.scrollTop = scroller.current!.scrollHeight;
  };

  // Links stay in the app's window: the page hands each one to `onLink`.
  const click = (event: React.MouseEvent) => {
    const link = (event.target as HTMLElement).closest("a[href]");
    if (!link) return;
    event.preventDefault();
    onLink(link.getAttribute("href")!);
  };

  return (
    <div
      className="relative h-full"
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
        className="isolate h-full overflow-y-auto"
        // Only the user stops the follow: the list moves its own scrollTop when a row above the view measures other
        // than its estimate, which on a slow machine left the follow off before the thread reached its end.
        onWheel={(event) => {
          if (event.deltaY !== 0) holdingDisclosure.current = false;
          if (event.deltaY < 0) following.current = false;
        }}
        onTouchMove={() => {
          holdingDisclosure.current = false;
          following.current = false;
        }}
        onKeyDown={(event) => {
          if (["ArrowUp", "PageUp", "Home", "ArrowDown", "PageDown", "End", " "].includes(event.key))
            holdingDisclosure.current = false;
          if (["ArrowUp", "PageUp", "Home"].includes(event.key)) following.current = false;
        }}
        onPointerDown={(event) => {
          // A press on the scrollbar lands on the scroller itself.
          if (event.target === event.currentTarget) {
            holdingDisclosure.current = false;
            following.current = false;
          }
        }}
        onScroll={(event) => {
          const element = event.currentTarget;
          const atEnd = element.scrollHeight - element.scrollTop - element.clientHeight < FOLLOW_SLACK;
          // Measuring an expanded row can deliver a scroll event inside FOLLOW_SLACK.
          // Only new scroll input may resume following after the disclosure.
          if (atEnd && !holdingDisclosure.current) following.current = true;
          setBehind(!atEnd);
        }}
        onClick={click}
        onAuxClick={click}
      >
        <div className="relative w-full" style={{ height: list.getTotalSize() }}>
          {list.getVirtualItems().map((item) => {
            const row = rows[item.index];
            const mini =
              item.index === lastHtml && row.id !== closedPlayer && item.index < (list.range?.startIndex ?? 0);
            return (
              <div
                key={item.key}
                data-index={item.index}
                data-row={row.kind}
                ref={list.measureElement}
                className={cn(
                  "flex w-full justify-center",
                  mini ? "pointer-events-none sticky top-3 z-10" : "absolute top-0 left-0",
                )}
                style={mini ? undefined : { transform: `translateY(${item.start}px)` }}
              >
                <div
                  className={cn(
                    "group relative w-full",
                    mini ? "pr-10 pl-6" : "max-w-[760px] px-6",
                    row.kind === "text" || row.kind === "user" ? "pb-1" : "pb-6",
                  )}
                >
                  {row.kind === "html" ? (
                    <div className="h-[360px]">
                      <div
                        className={cn(
                          "flex flex-col overflow-hidden rounded-lg",
                          mini
                            ? "pointer-events-auto ml-auto h-60 w-80 max-w-full border border-border bg-background shadow-md"
                            : "h-full",
                        )}
                      >
                        {mini && (
                          <div role="toolbar" aria-label="HTML preview" className="flex justify-end gap-1 p-1">
                            <IconButton
                              label="Scroll to the render"
                              icon="arrow-up"
                              onClick={() => showRow(item.index)}
                            />
                            <IconButton
                              label="Close the mini player"
                              icon="close"
                              onClick={() => setClosedPlayer(row.id)}
                            />
                          </div>
                        )}
                        <iframe
                          title="Agent frame"
                          sandbox=""
                          srcDoc={row.html}
                          className="min-h-0 w-full flex-1 border-0"
                        />
                      </div>
                    </div>
                  ) : (
                    <RowView
                      row={row}
                      streaming={item.index === streamed}
                      openKeys={keysOf(open, row.id)}
                      toggle={toggle}
                    />
                  )}
                  {onQuote && !comment && selection?.row === row.id && row.kind === "text" && (
                    <div role="toolbar" aria-label="Reply selection" className="mt-1 flex gap-1">
                      <button
                        type="button"
                        className="rounded border border-border px-2 py-1 text-xs"
                        onMouseDown={(event) => event.preventDefault()}
                        onClick={() => {
                          window.getSelection()?.removeAllRanges();
                          onQuote(selection.text);
                          setSelection(null);
                        }}
                      >
                        Quote
                      </button>
                      <button
                        type="button"
                        className="rounded border border-border px-2 py-1 text-xs"
                        onMouseDown={(event) => event.preventDefault()}
                        onClick={() => {
                          setComment({ row: row.id, quote: selection.text, note: "" });
                          window.getSelection()?.removeAllRanges();
                        }}
                      >
                        Comment
                      </button>
                      {onFork && (
                        <button
                          type="button"
                          className="rounded border border-border px-2 py-1 text-xs"
                          onMouseDown={(event) => event.preventDefault()}
                          onClick={() => fork(item.index, selection.text)}
                        >
                          Fork
                        </button>
                      )}
                      {onSideChat && (
                        <button
                          type="button"
                          className="rounded border border-border px-2 py-1 text-xs"
                          onMouseDown={(event) => event.preventDefault()}
                          onClick={() => {
                            window.getSelection()?.removeAllRanges();
                            setSelection(null);
                            setActionError("");
                            void onSideChat(promptsBefore(rows, item.index + 1), selection.text).catch((error) =>
                              setActionError(String(error)),
                            );
                          }}
                        >
                          Side chat
                        </button>
                      )}
                    </div>
                  )}
                  {onQuote && comment?.row === row.id && row.kind === "text" && (
                    <form
                      className="mt-2 grid gap-2"
                      onSubmit={(event) => {
                        event.preventDefault();
                        if (!comment.note.trim()) return;
                        onQuote(comment.quote, comment.note.trim());
                        setComment(null);
                      }}
                      onKeyDown={(event) => {
                        if (event.key === "Escape") {
                          event.stopPropagation();
                          setComment(null);
                        }
                      }}
                    >
                      <blockquote className="max-h-20 overflow-auto whitespace-pre-wrap border-l-2 border-border pl-2 text-sm">
                        {comment.quote}
                      </blockquote>
                      <textarea
                        autoFocus
                        aria-label="Comment on selected text"
                        className="rounded border border-border px-2 py-1 text-sm"
                        value={comment.note}
                        onChange={(event) => setComment({ ...comment, note: event.target.value })}
                      />
                      <div className="flex gap-2 text-sm">
                        <button type="submit" disabled={!comment.note.trim()}>
                          Add to draft
                        </button>
                        <button type="button" onClick={() => setComment(null)}>
                          Cancel
                        </button>
                      </div>
                    </form>
                  )}
                  {(row.kind === "user" || row.kind === "text") && (
                    <RowActions
                      side={row.kind === "user" ? "end" : "start"}
                      text={rowText(row)}
                      onFork={onFork ? () => fork(item.index, null) : undefined}
                      onRead={
                        row.kind === "text" && window.speechSynthesis
                          ? () => {
                              setActionError("");
                              speech.read(rowText(row), setActionError);
                            }
                          : undefined
                      }
                      onEdit={row.kind === "user" && onEditPrompt ? () => onEditPrompt(row.text) : undefined}
                      onRewind={
                        row.kind === "user" && onRewind ? () => onRewind(promptsBefore(rows, item.index)) : undefined
                      }
                    />
                  )}
                </div>
              </div>
            );
          })}
        </div>
        {waiting && !live && (
          <p role="status" className="mx-auto w-full max-w-[760px] px-6 pb-3 text-xs text-secondary">
            {waiting}
          </p>
        )}
      </div>
      {speech.reading && (
        <div className="absolute bottom-3 left-3 z-10 flex items-center gap-2 rounded-md border border-border bg-surface px-2 text-sm">
          <span role="status">Reading aloud</span>
          <IconButton label="Stop reading" icon="square" onClick={speech.stop} />
        </div>
      )}
      {actionError && <p role="alert">{actionError}</p>}
      <Minimap rows={rows} onPick={showRow} />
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
      {behind && (
        <button
          type="button"
          onClick={toEnd}
          className="absolute bottom-3 left-1/2 flex -translate-x-1/2 items-center gap-1 rounded-full border border-border bg-surface px-3 py-1 text-xs shadow-sm"
        >
          <Icon name="arrow-down" />
          Scroll to bottom
        </button>
      )}
    </div>
  );
}

function promptsBefore(rows: Row[], ix: number) {
  let count = 0;
  for (let at = 0; at < ix; at++) if (rows[at].kind === "user") count++;
  return count;
}

/** Under a prompt or a reply on hover or focus: copy, and on a prompt, rewind to it. */
function RowActions({
  side,
  text,
  onFork,
  onEdit,
  onRead,
  onRewind,
}: {
  onRead?: () => void;
  onEdit?: () => void;
  onFork?: () => void;
  side: "start" | "end";
  text: string;
  onRewind?: () => void;
}) {
  return (
    <div
      className={cn(
        "flex opacity-0 group-hover:opacity-100 focus-within:opacity-100",
        side === "end" ? "justify-end" : "justify-start",
      )}
    >
      <IconButton label="Copy" icon="copy" onClick={() => void navigator.clipboard.writeText(text)} />
      {onFork && <IconButton label="Fork from here" icon="git-branch" onClick={onFork} />}
      {onRead && <IconButton label="Read aloud" icon="volume-2" onClick={onRead} />}
      {onEdit && <IconButton label="Edit as a new prompt" icon="pencil" onClick={onEdit} />}
      {onRewind && <IconButton label="Rewind to here" icon="undo-2" onClick={onRewind} />}
    </div>
  );
}

/** A rail with one tick per prompt, placed by row index; a click on a tick shows that turn, a drag along the rail
 * scrolls through the rows. shortcut: ticks sit at row index, not pixel offset, since only shown rows are measured. */
function Minimap({ rows, onPick }: { rows: Row[]; onPick: (ix: number) => void }) {
  const turns = useMemo(() => {
    const turns: [number, string][] = [];
    for (let ix = 0; ix < rows.length; ix++) {
      const row = rows[ix];
      if (row.kind === "user") turns.push([ix, row.text.split("\n")[0].slice(0, 80)]);
    }
    return turns;
  }, [rows]);
  if (turns.length < 3) return null;
  const pick = (event: React.PointerEvent<HTMLElement>) => {
    const box = event.currentTarget.getBoundingClientRect();
    const fraction = Math.min(1, Math.max(0, (event.clientY - box.top) / box.height));
    onPick(Math.min(rows.length - 1, Math.floor(fraction * rows.length)));
  };
  return (
    <nav
      aria-label="Turns"
      className="absolute top-4 right-4 bottom-4 w-3 cursor-pointer"
      // A press on a tick is its click; a press between ticks or a drag picks the row under the pointer.
      onPointerDown={(event) => {
        if (event.target === event.currentTarget) pick(event);
      }}
      onPointerMove={(event) => {
        if (event.buttons !== 1) return;
        event.currentTarget.setPointerCapture(event.pointerId);
        pick(event);
      }}
    >
      {turns.map(([ix, text]) => (
        <button
          key={ix}
          type="button"
          title={text}
          aria-label={text}
          onClick={() => onPick(ix)}
          className="group/tick absolute left-0 flex h-1 w-full items-center"
          style={{ top: `${(ix / rows.length) * 100}%` }}
        >
          <span className="h-px w-full bg-secondary/50 group-hover/tick:bg-foreground" />
        </button>
      ))}
    </nav>
  );
}

/** Paints each match of `query` in the rows on screen; `current`, the n-th match of its row, in the stronger color.
 * shortcut: one registry for the window, so two threads finding at once paint only the last; name per view if lanes
 * need it. A match split across two text nodes (`**bold**` mid-word) is not painted. */
function paintMatches(scroller: HTMLElement, query: string, current: { row: number; nth: number } | undefined) {
  const needle = query.toLowerCase();
  const others: Range[] = [];
  const shown: Range[] = [];
  if (needle)
    for (const row of scroller.querySelectorAll<HTMLElement>("[data-index]")) {
      const ix = Number(row.dataset.index);
      const walker = document.createTreeWalker(row, NodeFilter.SHOW_TEXT);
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

function findLastText(rows: Row[]) {
  for (let ix = rows.length - 1; ix >= 0; ix--) if (rows[ix].kind === "text") return ix;
  return -1;
}

/** The open parts of row `id` as one string, so a row whose parts did not change skips its render. */
function keysOf(open: ReadonlySet<string>, id: number) {
  const keys: string[] = [];
  for (const key of open) if (key === String(id) || key.startsWith(`${id}:`)) keys.push(key);
  return keys.sort().join(" ");
}

type RowProps = { row: Row; streaming: boolean; openKeys: string; toggle: (key: string) => void };

const RowView = memo(function RowView({ row, streaming, openKeys, toggle }: RowProps) {
  const isOpen = (part?: number) =>
    openKeys.split(" ").includes(part === undefined ? `${row.id}` : `${row.id}:${part}`);
  const flip = (part?: number) => toggle(part === undefined ? `${row.id}` : `${row.id}:${part}`);
  switch (row.kind) {
    case "user":
      return <UserRow text={row.text} attachments={row.attachments} open={isOpen()} onFold={() => flip()} />;
    case "text":
      return <TextRow id={row.id} text={row.text} streaming={streaming} />;
    case "thought":
      return (
        <div>
          <Disclosure open={isOpen()} label="Thinking" onClick={() => flip()} />
          {isOpen() && <p className="ps-5 text-[13px] whitespace-pre-wrap text-secondary">{row.text}</p>}
        </div>
      );
    case "image":
      return <ImageRow src={`data:${row.mime};base64,${row.data}`} />;
    case "tools":
      return <ToolsRow calls={row.calls} isOpen={isOpen} flip={flip} />;
    case "report":
      return (
        <Card>
          <CardHead icon="bot">Report from {row.title}</CardHead>
          <Markdown text={row.text} smooth={false} />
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
          <Markdown text={row.text} smooth={false} />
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
                  entry.status === "completed" ? "text-success" : entry.status === "in_progress" ? "" : "text-secondary"
                }
              />
              <span className={cn(entry.status === "completed" && "text-secondary line-through")}>{entry.content}</span>
            </div>
          ))}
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
      return (
        <Card>
          <Markdown text={row.message} smooth={false} />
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
      return (
        <div
          role="alert"
          className={cn(
            "rounded-lg border px-3 py-2 text-[13px]",
            row.rateLimit ? "border-warning/40 bg-warning/10" : "border-danger/40 bg-danger/10",
          )}
        >
          {row.rateLimit && <p className="font-medium">Rate limited</p>}
          <p>{row.text}</p>
        </div>
      );
    case "footer":
      return <FooterRow started={row.started} ended={row.ended} compacted={row.compacted} />;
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
      {/* @rokartur/ui's chat bubble: the foreground mixed 9% into the surface, as in the gpui ADE. */}
      <div className="max-w-[85%] rounded-xl bg-[color-mix(in_oklab,var(--color-foreground)_9%,var(--color-background))] px-3 py-[7px] text-sm/[1.5]">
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
            <Attachment key={path} path={path} />
          ))}
        </div>
      )}
    </div>
  );
}

/** An image attachment as a thumbnail, any other file as a chip with its name. */
function Attachment({ path }: { path: string }) {
  const preview = useQuery({
    queryKey: ["preview", path],
    queryFn: () => attachmentPreview(path),
    staleTime: Infinity,
  });
  const name = path.split(/[\\/]/).pop()!;
  if (preview.data) return <img src={preview.data} alt={name} className="size-16 rounded-lg object-cover" />;
  return <Chip icon="file" label={name} />;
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

/** Mechanic 3: text streams into its last block; every finished block renders once. Mechanic 2: the reveal is paced. */
function TextRow({ id, text, streaming }: { id: number; text: string; streaming: boolean }) {
  const paced = useSmoothText(text, { streaming });
  const busy = streaming || paced.animating;
  const { finished, tail } = useMemo(() => finishedBlocks(paced.text), [paced.text]);
  return (
    <div data-reply={id} className="flex flex-col gap-3 text-sm/[1.6]">
      {finished.map(([key, block]) => (
        <Block key={key} text={block} />
      ))}
      {/* The kit's own streaming mode fades in each word and pulses a caret: with 8 sessions streaming that alone
          missed the frame budget (--bench-streams p95 33 ms), so the open block only has its syntax closed. */}
      <Markdown text={busy ? completeMarkdown(tail) : tail} smooth={false} />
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

const Block = memo(function Block({ text }: { text: string }) {
  return <Markdown text={text} smooth={false} />;
});

/** Markdown split at blank lines outside code fences. A blank line inside a list, or before an indented line, keeps
 * the blocks around it together, so a loose list stays one list. */
export function splitBlocks(text: string) {
  const blocks: string[] = [];
  const lines = text.split("\n");
  let current: string[] = [];
  let fence: string | null = null;
  for (let ix = 0; ix < lines.length; ix++) {
    const line = lines[ix];
    const marker = /^\s{0,3}(`{3,}|~{3,})/.exec(line)?.[1];
    if (marker && (fence === null || (marker[0] === fence[0] && marker.length >= fence.length)))
      fence = fence === null ? marker : null;
    const next = lines[ix + 1];
    const splits =
      fence === null &&
      line.trim() === "" &&
      current.length > 0 &&
      next !== undefined &&
      next.trim() !== "" &&
      !/^\s/.test(next) &&
      !(isListItem(current[0]) && isListItem(next));
    if (splits) {
      blocks.push(current.join("\n"));
      current = [];
    } else current.push(line);
  }
  blocks.push(current.join("\n"));
  return blocks;
}

function isListItem(line: string) {
  return /^\s*([-*+]|\d+[.)])\s/.test(line);
}

function ImageRow({ src }: { src: string }) {
  const dialog = useRef<HTMLDialogElement>(null);
  return (
    <>
      <button type="button" aria-label="Open image" onClick={() => dialog.current?.showModal()}>
        <img src={src} alt="" className="max-h-[360px] max-w-[480px] rounded-md" />
      </button>
      {/* The lightbox: a click anywhere or Escape closes it. */}
      <dialog
        ref={dialog}
        aria-label="Image"
        onClick={() => dialog.current?.close()}
        className="m-auto max-h-full max-w-full bg-transparent backdrop:bg-black/80"
      >
        <img src={src} alt="" className="max-h-[90vh] max-w-[90vw] object-contain" />
      </dialog>
    </>
  );
}

function ToolsRow({
  calls,
  isOpen,
  flip,
}: {
  calls: Call[];
  isOpen: (part?: number) => boolean;
  flip: (part?: number) => void;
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
            {isOpen(ix) && <CallDetail call={call} />}
          </div>
        ))}
    </div>
  );
}

function isRunning(call: Call) {
  return call.status === "pending" || call.status === "in_progress";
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

/** A call's command or input, its diffs, the last lines of its output and its exit code. */
function CallDetail({ call }: { call: Call }) {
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
  return (
    <div className="flex flex-col gap-1 ps-8">
      {input && <Code>{input}</Code>}
      {call.content.filter(isDiff).map((diff, ix) => (
        <DiffPreview key={ix} diff={diff} />
      ))}
      {tail && <Code>{lines.length > OUTPUT_TAIL ? `…\n${tail}` : tail}</Code>}
      {typeof exit === "number" && <p className="text-xs text-secondary">exit code {exit}</p>}
    </div>
  );
}

type Diff = { type: "diff"; path?: string; oldText?: string | null; newText?: string };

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

function DiffPreview({ diff }: { diff: Diff }) {
  return (
    <div className="overflow-hidden rounded-md bg-surface-muted font-mono text-xs">
      <p className="truncate px-2 py-1 text-secondary">{diff.path}</p>
      {diffLines(diff.oldText ?? "", diff.newText ?? "").map(([mark, line], ix) => (
        <p
          key={ix}
          className={cn(
            "px-2 whitespace-pre",
            mark === "-" ? "bg-danger/15 text-danger" : mark === "+" ? "bg-success/15 text-success" : "text-secondary",
          )}
        >
          {mark} {line}
        </p>
      ))}
    </div>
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

/** The turn's last row while it runs, the time so far; once it ends, its first row: how long it took, how it ended,
 * its tokens and its cost. */
function FooterRow({ started, ended, compacted }: { started: number; ended: TurnEnd | null; compacted: boolean }) {
  if (ended === null) return <WorkingFooter started={started} />;
  const took = seconds(ended.at - started);
  const label =
    ended.reason === "end_turn"
      ? `Worked for ${took}`
      : ended.reason === "cancelled"
        ? `Cancelled after ${took}`
        : ended.reason === "aborted"
          ? "Interrupted: the app closed during this turn"
          : `Ended (${ended.reason.replaceAll("_", " ")}) after ${took}`;
  return (
    <div className="flex gap-2 border-b border-border pb-2 text-[13px] text-secondary">
      <span className="flex-1">{label}</span>
      {ended.tokens && <span>{`${count(read(ended.tokens))} in, ${count(ended.tokens.output)} out`}</span>}
      {ended.cost !== null && ended.cost >= 0.0005 && <span>${ended.cost.toFixed(3)}</span>}
      {compacted && <span>compacted</span>}
    </div>
  );
}

/** Only a visible, running footer with motion enabled needs the one-second clock. */
function WorkingFooter({ started }: { started: number }) {
  const [motion] = useState(() => matchMedia("(prefers-reduced-motion: reduce)"));
  const [now, setNow] = useState<number | null>(() => (motion.matches ? null : Date.now()));
  useEffect(() => {
    let timer: number | undefined;
    const update = () => {
      window.clearInterval(timer);
      setNow(motion.matches ? null : Date.now());
      if (!motion.matches) timer = window.setInterval(() => setNow(Date.now()), 1000);
    };
    motion.addEventListener("change", update);
    update();
    return () => {
      motion.removeEventListener("change", update);
      window.clearInterval(timer);
    };
  }, [motion]);
  return (
    <p className="text-xs text-secondary">
      {now === null ? "Working" : <TextShimmer active>{`Working ${seconds(now - started)}`}</TextShimmer>}
    </p>
  );
}

function seconds(ms: number) {
  const total = Math.max(0, Math.floor(ms / 1000));
  return total < 60 ? `${total} s` : `${Math.floor(total / 60)} min ${total % 60} s`;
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
