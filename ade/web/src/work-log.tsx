// What the agent thought and did, as T3 Code's `TimelineWorkGroupRows.tsx`, `TimelineWorkEntryRow.tsx` and
// `V2ItemInspector.tsx` draw it. Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useEffect, useLayoutEffect, useRef, type ReactNode, type RefObject } from "react";
import { glide, placesOf, type Places } from "./coming";
import type { RecordedDiff as Diff } from "./diff-request";
import { Icon } from "./icon";
import { useLocale, useTranslation } from "./internationalization";
import { readImageFile } from "./ipc";
import { LinkedSessionCard } from "./linked-hosts-call-card";
import { linkedSessionOfCall } from "./linked-hosts-call";
import { baseName, mediaKind } from "./media";
import { MediaImage } from "./media-view";
import { pageOfCall } from "./page-view";
import { PageCard } from "./page-view-card";
import { PlanCard } from "./plan-card";
import { planOf } from "./plan-text";
import { DiffCounts, DiffPreview, OpenDiff } from "./recorded-diff";
import { CommandOutput, outputEnd, ShellCommandBlock } from "./shell-command-block";
import { diffLines, outputDiff, type Call, type Row, type Thought, type WorkPart } from "./thread";
import { Arguments, Code, isDiff } from "./tool-preview";
import {
  callIcon,
  callLabel,
  entryLabel,
  filesOf,
  groupIcon,
  groupLabel,
  inside,
  liveCall,
  plainText,
  thoughtLabel,
  thoughtLine,
} from "./tool-summary";
import { TranscriptMarkdown, type MarkdownOptions } from "./transcript-markdown";
import { isRunning, shellResult, standsAlone, truncation } from "./transcript-model";
import { WidgetCallCard } from "./widgets-card";
import { widgetOfCall } from "./widgets-call";
import { Unfold } from "./unfold";
import { WORK_FOCUS, WorkDetails, WorkRow } from "./work-row";

/** The rows of a file's diff under its closed call, before "+N lines". */
const INLINE_DIFF_LINES = 14;
/** The height of a closed row in an open group, and how many rows over its height a group still shows whole. */
const ROW_HEIGHT = 28;
const SLACK = 2 * ROW_HEIGHT;
const GLIDING = 40;

type Props = {
  row: Extract<Row, { kind: "thought" | "tools" }>;
  session: string;
  cwd?: string;
  /** The running turn does this now. */
  live: boolean;
  open: boolean;
  onToggle: () => void;
  isPartOpen: (ix: number, thought: boolean) => boolean;
  onTogglePart: (ix: number) => void;
  inlineDiffs: boolean;
  markdown: MarkdownOptions;
  onOpenDiff?: (path: string, change: Diff) => void;
  openBrowser?: (url: string) => void;
};

type Line = { part: WorkPart; ix: number };

const isThought = (part: WorkPart): part is Thought => "text" in part;

/** The thoughts and calls between two messages: one line that says what they did, and opens to a list of them. Pages,
 * plans and widgets the calls made stand under it, whether it is open or not. */
export function WorkGroup(props: Props) {
  const { row, session, cwd, live, open, onToggle, markdown, isPartOpen, onTogglePart, openBrowser } = props;
  const lines = linesOf(row);
  const calls = lines.flatMap(({ part }) => (isThought(part) ? [] : [part]));
  const thoughts = lines.flatMap(({ part }) => (isThought(part) ? [part] : []));
  const results = row.kind === "tools" ? [...row.calls, ...(row.cards ?? [])] : [];
  const single = !live && lines.length === 1 ? lines[0] : undefined;
  const list = useRef<HTMLDivElement>(null);
  const before = useRef<Places | null>(null);
  useLayoutEffect(() => {
    if (before.current && list.current) glide(list.current, before.current);
    before.current = null;
  });
  const togglePart = (at: number) => {
    // Those that follow glide, as far as a screen of them goes.
    const rest = [...(list.current?.children ?? [])].slice(at + 1, at + 1 + GLIDING);
    if (list.current) before.current = placesOf(list.current, rest);
    onTogglePart(lines[at]!.ix);
  };
  return (
    <>
      {single && <PartRow {...props} part={single.part} />}
      {/* Claude sends empty pieces for up to 15 s before the first words of a thought. */}
      {!single && (live || lines.length > 0) && (
        <div>
          <GroupHead {...props} calls={calls} thoughts={thoughts} />
          <Unfold open={open}>
            {open && calls.length === 0 && <Thoughts thoughts={thoughts} live={live} markdown={markdown} />}
            {open && calls.length > 0 && (
              <WorkList id={`${session}:${row.id}`} count={lines.length} rows={list}>
                {lines.map((line, at) => (
                  <PartRow
                    key={line.ix}
                    {...props}
                    part={line.part}
                    grouped
                    open={isPartOpen(line.ix, isThought(line.part))}
                    onToggle={() => togglePart(at)}
                  />
                ))}
              </WorkList>
            )}
          </Unfold>
          {!open && calls.map((call) => <InlineDiffs key={call.id} {...props} call={call} onMore={onToggle} />)}
        </div>
      )}
      <ViewedImages calls={calls} session={session} cwd={cwd} />
      {results.map((call) => (
        <Result key={call.id} call={call} session={session} cwd={cwd} markdown={markdown} openBrowser={openBrowser} />
      ))}
    </>
  );
}

function linesOf(row: Props["row"]): Line[] {
  const parts: readonly WorkPart[] = row.kind === "thought" ? [row] : (row.parts ?? row.calls);
  return parts.flatMap((part, ix) => ((isThought(part) ? part.text.trim() : !standsAlone(part)) ? [{ part, ix }] : []));
}

function GroupHead({
  row,
  cwd,
  live,
  open,
  onToggle,
  calls,
  thoughts,
}: Props & { calls: Call[]; thoughts: Thought[] }) {
  const t = useTranslation();
  const { formattingLocale } = useLocale();
  if (live) {
    const call = liveCall(calls);
    const thought = open ? "" : thoughtLine(thoughts.at(-1)?.text ?? "");
    return (
      <WorkRow
        icon={call ? callIcon(call) : "brain"}
        label={call ? callLabel(call, t, cwd) : t("Thinking")}
        about={call?.id ?? "thinking"}
        above={thought ? { icon: "brain", label: thought } : undefined}
        live={call ? "text" : "row"}
        open={open}
        onClick={onToggle}
      />
    );
  }
  if (calls.length === 0)
    return (
      <WorkRow
        icon="brain"
        label={thoughtLabel(thoughts.length, t)}
        about="all"
        at={row.at}
        open={open}
        onClick={onToggle}
      />
    );
  // A call that waits for an answer still runs, though nothing is under way.
  const running = calls.findLast(isRunning);
  const label = running ? callLabel(running, t, cwd) : groupLabel(calls, t, formattingLocale);
  return (
    <WorkRow
      icon={running ? callIcon(running) : groupIcon(calls)}
      label={label}
      about={running?.id ?? "all"}
      failedLabel={calls.at(-1)!.status === "failed" ? `${label}, ${t("tool call failed")}` : undefined}
      at={row.at}
      open={open}
      onClick={onToggle}
    />
  );
}

/** "Thinking" while no call or reply shows what the turn does, or how many subagents it waits on. */
export function ThinkingRow({ subagents }: { subagents: number }) {
  const t = useTranslation();
  if (subagents === 0) return <WorkRow icon="brain" label={t("Thinking")} about="thinking" live="row" />;
  const label = t(subagents === 1 ? "Waiting on {count} subagent" : "Waiting on {count} subagents", {
    count: subagents,
  });
  return <WorkRow icon="bot" label={label} about="subagents" live="row" />;
}

/** Where each open list was left, by session and row: the virtual list drops the rows out of sight. */
const places = new Map<string, number>();

/** The rows of an open group, which scroll once they are more than ten. New ones stay in sight while its end is. */
function WorkList({
  id,
  count,
  rows,
  children,
}: {
  id: string;
  count: number;
  rows: RefObject<HTMLDivElement | null>;
  children: ReactNode;
}) {
  const t = useTranslation();
  const box = useRef<HTMLDivElement>(null);
  const atEnd = useRef(false);
  const counted = useRef(count);
  useLayoutEffect(() => {
    box.current!.scrollTop = places.get(id) ?? 0;
  }, [id]);
  // A render opens, closes or adds rows; what grows between renders, such as a picture, the observer sees.
  useLayoutEffect(() => {
    const list = box.current!;
    const follows = count > counted.current && atEnd.current;
    counted.current = count;
    fitList(list);
    if (follows) list.scrollTop = list.scrollHeight;
    atEnd.current = markEdges(list);
  });
  useEffect(() => {
    const list = box.current!;
    const observer = new ResizeObserver(() =>
      requestAnimationFrame(() => {
        fitList(list);
        atEnd.current = markEdges(list);
      }),
    );
    observer.observe(list);
    observer.observe(list.firstElementChild!);
    return () => observer.disconnect();
  }, []);
  return (
    <div className="ps-4">
      <div
        ref={box}
        role="region"
        aria-label={t("Tool calls")}
        tabIndex={0}
        className={cn("work-list", WORK_FOCUS)}
        onScroll={({ currentTarget }) => {
          places.set(id, currentTarget.scrollTop);
          atEnd.current = markEdges(currentTarget);
        }}
      >
        <div ref={rows}>{children}</div>
      </div>
    </div>
  );
}

/** The list grows by what its open rows take over their closed height, and by the last rows when only a few are left. */
function fitList(list: HTMLElement) {
  let opened = 0;
  for (const row of list.querySelectorAll<HTMLElement>(":scope > div > [data-open]"))
    opened += Math.max(0, row.offsetHeight - ROW_HEIGHT);
  list.style.setProperty("--opened", `${opened}px`);
  list.style.setProperty("--slack", "0px");
  const over = list.scrollHeight - list.clientHeight;
  if (over > 0 && over < SLACK) list.style.setProperty("--slack", `${SLACK}px`);
}

/** Fades the edges with rows behind them; true when the last row is in sight. */
function markEdges(list: HTMLElement) {
  const below = list.scrollHeight - list.clientHeight - list.scrollTop > 1;
  list.toggleAttribute("data-above", list.scrollTop > 1);
  list.toggleAttribute("data-below", below);
  return !below;
}

type PartProps = Pick<Props, "cwd" | "live" | "open" | "onToggle" | "inlineDiffs" | "markdown" | "onOpenDiff"> & {
  /** In an open group, whose list spaces it. */
  grouped?: boolean;
};

function PartRow({ part, ...props }: PartProps & { part: WorkPart }) {
  const { live, markdown, grouped = false, open, onToggle } = props;
  const t = useTranslation();
  if (!isThought(part)) return <CallRow {...props} call={part} />;
  return (
    <div className={cn(grouped && "min-h-7")} data-open={open ? "" : undefined}>
      <WorkRow
        icon="brain"
        label={open ? t("Thought") : plainText(part.text)}
        at={part.at}
        grouped={grouped}
        open={open}
        onClick={onToggle}
      />
      <Unfold open={open}>{open && <Thoughts thoughts={[part]} live={live} markdown={markdown} />}</Unfold>
    </div>
  );
}

function Thoughts({ thoughts, live, markdown }: { thoughts: Thought[]; live: boolean; markdown: MarkdownOptions }) {
  const t = useTranslation();
  return (
    <WorkDetails follow={live}>
      {thoughts.length === 0 && <p className="text-muted">{t("No thoughts yet.")}</p>}
      {thoughts.map((thought) => (
        <div key={thought.id} className="transcript-markdown">
          <TranscriptMarkdown text={thought.text} options={markdown} />
        </div>
      ))}
    </WorkDetails>
  );
}

function CallRow(props: PartProps & { call: Call }) {
  const { call, cwd, grouped = false, open, onToggle } = props;
  const t = useTranslation();
  const label = entryLabel(call, t, cwd);
  const failed = call.status === "failed" && !call.declined;
  return (
    <div
      data-script={call.script}
      data-open={open ? "" : undefined}
      className={cn(grouped && "min-h-7", call.script && "ms-8 border-s border-border ps-1")}
    >
      <WorkRow
        icon={callIcon(call)}
        label={label}
        failed={failed}
        failedLabel={failed ? `${label}, ${t("tool call failed")}` : undefined}
        at={call.at}
        grouped={grouped}
        open={open}
        onClick={onToggle}
      />
      <Unfold open={open}>{open && <CallDetail {...props} />}</Unfold>
      {!open && <InlineDiffs {...props} onMore={onToggle} />}
    </div>
  );
}

type DetailProps = Pick<Props, "cwd" | "inlineDiffs" | "onOpenDiff"> & { call: Call };

/** What a finished edit changed, under its closed call, as the terminal shows it with `inline_diffs`. */
function InlineDiffs({ call, inlineDiffs, onOpenDiff, onMore }: DetailProps & { onMore: () => void }) {
  if (!inlineDiffs || call.status !== "completed") return null;
  const diffs = diffsOf(call);
  if (diffs.length === 0) return null;
  return (
    <div data-inline-diff={call.id} className="ms-7 flex flex-col gap-1 py-1">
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

/** What an open call ran, read or changed, and what came of it. */
function CallDetail({ call, cwd, inlineDiffs, onOpenDiff }: DetailProps) {
  const t = useTranslation();
  const cut = truncation(call.input) ?? truncation(call.content) ?? truncation(call.output);
  const text = contentText(call);
  const command = commandOf(call);
  const edits = call.kind === "edit" ? diffsOf(call) : [];
  const cell = (call.input as { new_source?: unknown } | null)?.new_source;
  return (
    <div className={cn("ms-1 flex flex-col gap-1.5", edits.length > 0 ? "my-0.5" : "mt-0.5 mb-1.5 pb-2")}>
      {command !== undefined && (
        <ShellCommandBlock command={command} exit={exitOf(call)}>
          <CommandOutput text={text} running={isRunning(call)} />
        </ShellCommandBlock>
      )}
      {edits.map(({ diff, lines }, ix) => {
        const onOpen = onOpenDiff && diff.path ? () => onOpenDiff(diff.path!, diff) : undefined;
        // Without the diff panel, and with the diffs turned on in the thread, its lines show here.
        if (!onOpen || inlineDiffs) return <DiffPreview key={ix} diff={diff} lines={lines} onOpen={onOpen} />;
        return (
          <div key={ix} className="work-code flex items-center gap-2 text-foreground">
            {edits.length > 1 && <span className="min-w-0 truncate">{inside(diff.path!, cwd)}</span>}
            <DiffCounts diff={diff} />
            <OpenDiff onOpen={onOpen} />
          </div>
        );
      })}
      {command === undefined && edits.length === 0 && (
        <div className="flex flex-col gap-1.5">
          {typeof cell === "string" && <Code>{cell}</Code>}
          {hasArguments(call) && <Arguments input={call.input as object} />}
          {text && <Code>{outputEnd(text).shown}</Code>}
        </div>
      )}
      {cut && (
        <p className="flex items-center gap-1 text-xs text-warning">
          <Icon name="circle-alert" className="size-3.5" />
          {t("Truncated: {size} of this record was cut to keep the thread small", { size: cut })}
        </p>
      )}
    </div>
  );
}

function commandOf(call: Call) {
  const command = (call.input as { command?: unknown } | null)?.command;
  return typeof command === "string" ? command : undefined;
}

function exitOf(call: Call) {
  const { exit_code, exitCode } = (call.output ?? {}) as { exit_code?: unknown; exitCode?: unknown };
  const exit = exit_code ?? exitCode;
  return typeof exit === "number" ? exit : undefined;
}

/** A read says all in its row, and an edit's input is its diff. */
function hasArguments({ kind, input }: Call) {
  return kind !== "read" && kind !== "edit" && input !== null && typeof input === "object" && !Array.isArray(input);
}

/** What the call printed. */
function contentText(call: Call) {
  return call.content
    .map((item) => {
      const block = item as { type?: string; content?: { text?: string } };
      return block.type === "content" ? (block.content?.text ?? "") : "";
    })
    .join("");
}

/** The files a call changed, from its record, or from the answer of an edit in Agent's CLI, whose window gets no copy of
 * the file. */
function diffsOf(call: Call): { diff: Diff; lines?: [string, string][] }[] {
  const recorded = call.content
    .filter(isDiff)
    .filter((diff) => diffLines(diff.oldText ?? "", diff.newText ?? "").length > 0);
  if (recorded.length > 0) return recorded.map((diff) => ({ diff }));
  if (call.kind !== "edit") return [];
  const lines = outputDiff(contentText(call));
  if (lines.length === 0) return [];
  const side = (left: string) => lines.flatMap(([mark, line]) => (mark === left ? [] : [line])).join("\n");
  const path = (call.input as { file_path?: unknown } | null)?.file_path;
  const diff: Diff = {
    type: "diff",
    path: typeof path === "string" ? path : undefined,
    oldText: side("+"),
    newText: side("-"),
  };
  return [{ diff, lines }];
}

type ResultProps = Pick<Props, "session" | "cwd" | "markdown" | "openBrowser"> & { call: Call };

/** A call whose result is the user's to see: a shell escape's output, a plan, a Page, a session or a widget. */
function Result({ call, session, cwd, markdown, openBrowser }: ResultProps) {
  const t = useTranslation();
  if (shellResult(call)) {
    const status = isRunning(call)
      ? "Running command"
      : call.status === "completed"
        ? "Command completed"
        : "Command failed";
    return (
      <div key={call.id} data-shell-result={call.status} className="py-0.5">
        <p className="sr-only">{t(status)}</p>
        <CallDetail call={call} cwd={cwd} inlineDiffs={false} />
      </div>
    );
  }
  const plan = planOf(call);
  if (plan) return <PlanCard plan={plan} session={session} cwd={cwd} markdown={markdown} />;
  const page = pageOfCall(call);
  if (page) return <PageCard page={page} onOpen={openBrowser} />;
  const started = linkedSessionOfCall(call);
  if (started) return <LinkedSessionCard started={started} />;
  const widget = widgetOfCall(call);
  return widget && <WidgetCallCard widget={widget} />;
}

type Picture = { key: string; path?: string; src?: string };

/** The pictures the calls read or answered with, small under their group. */
function ViewedImages({ calls, session, cwd }: { calls: Call[]; session: string; cwd?: string }) {
  const pictures = picturesOf(calls, cwd);
  if (pictures.length === 0) return null;
  return (
    <div className="flex flex-wrap items-start gap-2 px-0.5 empty:hidden">
      {pictures.map(({ key, path, src }) =>
        src ? <Thumbnail key={key} src={src} /> : <FilePicture key={key} session={session} path={path!} />,
      )}
    </div>
  );
}

export function picturesOf(calls: readonly Call[], cwd?: string): Picture[] {
  const pictures = new Map<string, Picture>();
  for (const call of calls) {
    if (call.status !== "completed") continue;
    const own = call.content.flatMap((item, ix) => {
      const block = (item as { type?: string; content?: { type?: string; data?: unknown; mimeType?: unknown } })
        .content;
      if (block?.type !== "image" || typeof block.data !== "string" || typeof block.mimeType !== "string") return [];
      return [{ key: `${call.id}:${ix}`, src: `data:${block.mimeType};base64,${block.data}` }];
    });
    for (const picture of own) pictures.set(picture.key, picture);
    const file = call.kind === "read" && own.length === 0 ? filesOf(call)[0] : undefined;
    if (file && mediaKind(file) === "image") pictures.set(file, { key: file, path: inside(file, cwd) });
  }
  return [...pictures.values()];
}

/** The host reads only from the session's folder: a picture from elsewhere does not show. */
function FilePicture({ session, path }: { session: string; path: string }) {
  const { data } = useQuery({
    queryKey: ["viewed-image", session, path],
    queryFn: () => readImageFile(session, path),
    staleTime: Infinity,
    retry: false,
  });
  return data ? <Thumbnail src={data} name={baseName(path)} /> : null;
}

function Thumbnail({ src, name }: { src: string; name?: string }) {
  return <MediaImage src={src} name={name} className="max-h-40 max-w-full rounded-control ring-1 ring-border" />;
}
