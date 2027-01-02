// A command with its output, after T3 Code's `ShellCommandBlock.tsx` and `CommandOutputPanel.tsx`. Copyright (c) 2026
// T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { parseAnsi, useHighlightedLines, type AnsiSpan } from "@rokartur/ui/code-viewer";
import { cn } from "cn";
import {
  Fragment,
  useEffect,
  useId,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type CSSProperties,
  type ReactNode,
  type RefObject,
} from "react";
import { useTranslation } from "./internationalization";
import { MoreChevron } from "./work-row";
import "./work-row.css";

/** An open row draws at most the end of a long output. */
const MAX_LINES = 500;
const MAX_CHARS = 64_000;
const FOLLOW_SLACK = 8;
const MIN_HEIGHT = 16;
const MAX_HEIGHT = 640;
const KEY_STEP = 16;

export function ShellCommandBlock({
  command,
  exit,
  children,
}: {
  command?: string;
  /** Shown only when the command failed with it. */
  exit?: number;
  children?: ReactNode;
}) {
  const t = useTranslation();
  return (
    <div className="work-code overflow-hidden rounded-control border border-border bg-(--transcript-code-surface) select-text">
      {(command || !!exit) && (
        <div className="flex items-baseline gap-2 bg-foreground/5 px-3 py-1.5">
          {command && (
            <>
              <span aria-hidden="true" className="text-muted select-none">
                $
              </span>
              <CommandText command={command.trim()} />
            </>
          )}
          {!!exit && <span className="ms-auto shrink-0 text-danger">{t("exit {code}", { code: exit })}</span>}
        </div>
      )}
      <div
        role="region"
        aria-label={t("Output")}
        className="border-t border-border px-3 py-1.5 wrap-anywhere whitespace-pre-wrap first:border-t-0 empty:hidden"
      >
        {children}
      </div>
    </div>
  );
}

function CommandText({ command }: { command: string }) {
  const t = useTranslation();
  const id = useId();
  const box = useRef<HTMLDivElement>(null);
  const [open, setOpen] = useState(false);
  const [clipped, setClipped] = useState(false);
  const lines = useHighlightedLines(command, "bash");
  useEffect(() => {
    const element = box.current!;
    const observer = new ResizeObserver(() => setClipped(element.scrollHeight > element.clientHeight + 1));
    observer.observe(element);
    return () => observer.disconnect();
  }, []);
  return (
    <div className="min-w-0 flex-1">
      <div
        id={id}
        ref={box}
        className={cn(
          "wrap-anywhere whitespace-pre-wrap text-foreground/85 [&_span[style]]:text-(--shiki-light) dark:[&_span[style]]:text-(--shiki-dark)",
          !open && "line-clamp-4",
        )}
      >
        {lines.map(({ text, tokens }, ix) => (
          <Fragment key={ix}>
            {ix > 0 && "\n"}
            {/* The kit types them as always there, but until its grammar loads there are none. */}
            {tokens?.map((token) => (
              <span key={token.offset} style={token.htmlStyle as CSSProperties}>
                {token.content}
              </span>
            )) ?? text}
          </Fragment>
        ))}
      </div>
      {(clipped || open) && (
        <button
          type="button"
          aria-expanded={open}
          aria-controls={id}
          onClick={() => setOpen(!open)}
          className="mt-1 flex cursor-pointer items-center gap-1 rounded-sm font-sans text-xs text-muted hover:text-foreground"
        >
          {t(open ? "Show less" : "Show more")}
          <MoreChevron open={open} />
        </button>
      )}
    </div>
  );
}

/** What a command printed, in its terminal colors. It follows new lines while its end is in sight. */
export function CommandOutput({ text, running }: { text: string; running: boolean }) {
  const t = useTranslation();
  const box = useRef<HTMLDivElement>(null);
  const atEnd = useRef(true);
  const [height, setHeight] = useState<number>();
  const { shown, cut } = useMemo(() => outputEnd(text), [text]);
  const lines = useMemo(() => parseAnsi(shown), [shown]);
  useLayoutEffect(() => {
    if (box.current && atEnd.current) box.current.scrollTop = box.current.scrollHeight;
  });
  if (!text) return running ? null : <p className="text-muted italic">{t("No output.")}</p>;
  return (
    <>
      <div
        ref={box}
        onScroll={({ currentTarget: { scrollHeight, scrollTop, clientHeight } }) => {
          atEnd.current = scrollHeight - scrollTop - clientHeight <= FOLLOW_SLACK;
        }}
        className="work-ansi max-h-80 overflow-auto text-muted"
        style={{ maxHeight: height && `min(${height}px, 60dvh)` }}
      >
        {cut && <p className="italic">{t("Earlier output not shown")}</p>}
        {lines.map((spans, ix) => (
          <Fragment key={ix}>
            {ix > 0 && "\n"}
            {spans.map((span, at) => (
              <Span key={at} span={span} />
            ))}
          </Fragment>
        ))}
      </div>
      <ResizeHandle output={box} onResize={setHeight} />
    </>
  );
}

/** The last lines of `text`, and whether some came before them. */
export function outputEnd(text: string) {
  const whole = text.endsWith("\n") ? text.slice(0, -1) : text;
  const lines = whole.slice(-MAX_CHARS).split("\n");
  // The first line may start in the middle.
  if (whole.length > MAX_CHARS && lines.length > 1) lines.shift();
  const shown = lines.slice(-MAX_LINES).join("\n");
  return { shown, cut: shown.length < whole.length };
}

export function Span({ span: { text, style } }: { span: AnsiSpan }) {
  const { bold, dim, italic, underline, strikethrough, inverse } = style;
  const [fg, bg] = inverse ? [style.bg ?? "background", style.fg ?? "foreground"] : [style.fg, style.bg];
  if (!fg && fg !== 0 && !bg && bg !== 0 && !bold && !dim && !italic && !underline && !strikethrough) return text;
  return (
    <span
      style={{
        color: colorOf(fg),
        backgroundColor: colorOf(bg),
        fontWeight: bold ? 700 : undefined,
        opacity: dim ? 0.7 : undefined,
        fontStyle: italic ? "italic" : undefined,
        textDecoration: [underline && "underline", strikethrough && "line-through"].filter(Boolean).join(" "),
      }}
    >
      {text}
    </span>
  );
}

function colorOf(color?: number | string) {
  if (typeof color === "number") return `var(--ansi-${color})`;
  return color === "background" || color === "foreground" ? `var(--${color})` : color;
}

function ResizeHandle({
  output,
  onResize,
}: {
  output: RefObject<HTMLDivElement | null>;
  onResize: (height?: number) => void;
}) {
  const t = useTranslation();
  const drag = useRef<number | null>(null);
  const [height, setHeight] = useState(MIN_HEIGHT);
  const most = Math.min(MAX_HEIGHT, Math.floor(window.innerHeight * 0.6));
  const resize = (next: number) => onResize(Math.max(MIN_HEIGHT, Math.min(most, next)));
  useEffect(() => {
    const observer = new ResizeObserver(() => setHeight(output.current?.offsetHeight ?? MIN_HEIGHT));
    observer.observe(output.current!);
    return () => observer.disconnect();
  }, [output]);
  const keys: Record<string, () => void> = {
    ArrowUp: () => resize(height - KEY_STEP),
    ArrowDown: () => resize(height + KEY_STEP),
    Home: () => resize(MIN_HEIGHT),
    End: () => resize(most),
    Enter: () => onResize(),
  };
  return (
    <div
      role="separator"
      aria-orientation="horizontal"
      aria-label={t("Resize command output")}
      aria-valuemin={MIN_HEIGHT}
      aria-valuemax={Math.max(height, most)}
      aria-valuenow={height}
      tabIndex={0}
      className="group/resize -mx-3 -mb-1.5 flex h-3 cursor-row-resize touch-none items-center justify-center outline-none select-none any-pointer-coarse:h-5"
      onPointerDown={(event) => {
        if (event.button !== 0) return;
        event.preventDefault();
        event.currentTarget.setPointerCapture(event.pointerId);
        drag.current = event.clientY - output.current!.offsetHeight;
      }}
      onPointerMove={(event) => {
        if (drag.current !== null) resize(event.clientY - drag.current);
      }}
      onLostPointerCapture={() => (drag.current = null)}
      onDoubleClick={() => onResize()}
      onKeyDown={(event) => {
        const act = keys[event.key];
        if (!act) return;
        act();
        event.preventDefault();
        event.stopPropagation();
      }}
    >
      <span
        aria-hidden="true"
        className="h-0.5 w-8 rounded-full bg-muted/35 group-hover/resize:bg-muted group-focus-visible/resize:bg-accent group-active/resize:bg-accent"
      />
    </div>
  );
}
