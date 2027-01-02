// A reply's Markdown as T3 Code's ChatMarkdown draws it (CHAT-46, CHAT-47, CHAT-48): the kit's `Markdown`, with code
// blocks that open wrapped as `wordWrap` says, `<details>` sections, Mermaid diagrams and, with `math`, formulas.
import {
  CodeViewerCode,
  CodeViewerHeader,
  CodeViewerIcon,
  CodeViewerRoot,
  languageInfo,
  useCodeViewer,
} from "@rokartur/ui/code-viewer";
import { Markdown, MarkdownTable, type Components } from "@rokartur/ui/markdown";
import { cn } from "cn";
import {
  createContext,
  isValidElement,
  memo,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useRef,
  useState,
  type ComponentProps,
  type ReactNode,
} from "react";
import { codePath } from "./code-path";
import { FileGlyph } from "./file-glyph";
import { fileMark } from "./file-kind";
import { msg, useTranslation } from "./internationalization";
import { CopyButton, MessageButton } from "./message-button";
import { markedSpaces, promptMarkdown, promptMention } from "./prompt-markdown";
import { runnableCommand } from "./run-command";
import { Tip } from "./tooltip";
import { FileLink, MentionLink } from "./transcript-chips";
import { fileChip } from "./transcript-links";
import { displayMathAt, markInlineMath, markedMath, type MathSpan } from "./transcript-math";
import { renderUiBlock } from "./transcript-ui";
import "./transcript.css";

export type MarkdownOptions = {
  wordWrap: boolean;
  math: boolean;
  /** Types a shell fence's command in the thread's terminal; without it no fence offers to. */
  onRunCommand?: (command: string) => void;
};

export type Segment =
  | { kind: "markdown"; text: string }
  | { kind: "code"; language: string; meta: string; code: string; open: boolean }
  | { kind: "mermaid"; code: string; open: boolean }
  | { kind: "math"; tex: string }
  | { kind: "details"; summary: string; body: string; open: boolean };

const FENCE = /^(\s{0,3})(`{3,}|~{3,})(.*)$/;

/**
 * `text` cut where the kit's Markdown cannot draw what T3 Code draws: a code fence at the margin (a fence inside a list
 * item stays in its list, with the kit's own block), a `mermaid` or `math` fence, display math on lines of its own,
 * and, with `html`, a `<details>` section. A fence holds its text whole, so `<details>` or `$$` in a fence stays code.
 */
export function segments(text: string, math: boolean, html = true): Segment[] {
  const lines = text.split("\n");
  const out: Segment[] = [];
  let buffer: string[] = [];
  const flush = () => {
    if (buffer.some((line) => line.trim() !== "")) out.push({ kind: "markdown", text: buffer.join("\n") });
    buffer = [];
  };
  for (let ix = 0; ix < lines.length; ix++) {
    const line = lines[ix];
    const fence = FENCE.exec(line);
    if (fence && fence[1] === "" && !(fence[2][0] === "`" && fence[3].includes("`"))) {
      const [, , marker, info] = fence;
      const close = new RegExp(`^\\s{0,3}${marker[0] === "`" ? "`" : "~"}{${marker.length},}\\s*$`);
      let end = ix + 1;
      while (end < lines.length && !close.test(lines[end])) end++;
      const code = lines.slice(ix + 1, end).join("\n");
      const [language = "", ...meta] = info.trim().split(/\s+/);
      const open = end >= lines.length;
      flush();
      if (language === "mermaid") out.push({ kind: "mermaid", code, open });
      else if (language === "math" && math) out.push({ kind: "math", tex: code.trim() });
      else out.push({ kind: "code", language, meta: meta.join(" "), code, open });
      ix = end;
      continue;
    }
    if (math && /^\s{0,3}(\$\$|\\\[)/.test(line)) {
      const block = displayMathAt(lines, ix);
      if (block) {
        flush();
        out.push({ kind: "math", tex: block.tex });
        ix = block.end - 1;
        continue;
      }
    }
    if (html && /^\s{0,3}<details(\s[^>]*)?>/i.test(line)) {
      const section = detailsAt(lines, ix);
      flush();
      out.push(section.segment);
      ix = section.end - 1;
      continue;
    }
    buffer.push(line);
  }
  flush();
  return out;
}

/** The `<details>` section that opens at line `at`, to its matching `</details>` or, while it streams, the end. */
function detailsAt(lines: readonly string[], at: number) {
  const first = lines[at].trim();
  const open = /^<details\s[^>]*\bopen\b/i.test(first);
  let depth = 0;
  let end = at;
  let fence: string | null = null;
  const inner: string[] = [];
  for (; end < lines.length; end++) {
    let line = lines[end];
    const marker = /^\s{0,3}(`{3,}|~{3,})/.exec(line)?.[1];
    if (marker && (fence === null || (marker[0] === fence[0] && marker.length >= fence.length)))
      fence = fence === null ? marker : null;
    else if (fence === null) {
      depth += (line.match(/<details(\s[^>]*)?>/gi) ?? []).length;
      depth -= (line.match(/<\/details>/gi) ?? []).length;
    }
    if (end === at) line = line.replace(/^\s*<details(\s[^>]*)?>/i, "");
    if (depth <= 0 && fence === null) {
      inner.push(line.replace(/<\/details>\s*$/i, ""));
      end++;
      break;
    }
    inner.push(line);
  }
  const body = inner.join("\n");
  const summary = /<summary>([\s\S]*?)<\/summary>/i.exec(body);
  return {
    segment: {
      kind: "details" as const,
      // The summary is one line of text: tags and inline Markdown marks drop out.
      summary: summary ? summary[1].replace(/<[^>]+>|\*\*|__|`/g, "").trim() : "",
      body: (summary ? body.replace(summary[0], "") : body).replace(/^\s*\n/, "").replace(/\s+$/, ""),
      open,
    },
    end,
  };
}

/** A reply's text, or a block of it. `streaming` marks the block still coming: a diagram waits for its end. `prompt`
 * marks what the user wrote: its lines and mentions stay as typed, and its HTML is text. */
export const TranscriptMarkdown = memo(function TranscriptMarkdown({
  text,
  options,
  streaming = false,
  prompt = false,
}: {
  text: string;
  options: MarkdownOptions;
  streaming?: boolean;
  prompt?: boolean;
}) {
  const parts = useMemo(
    () => segments(prompt ? promptMarkdown(text) : text, options.math, !prompt),
    [text, prompt, options.math],
  );
  if (parts.length === 1 && parts[0].kind === "markdown")
    return <Prose text={parts[0].text} math={options.math} prompt={prompt} />;
  return (
    <div data-transcript-segments="" className="flex min-w-0 flex-col gap-3">
      {parts.map((part, ix) => (
        <Part key={`${ix}:${part.kind}`} part={part} options={options} streaming={streaming} prompt={prompt} />
      ))}
    </div>
  );
});

function Part({
  part,
  options,
  streaming,
  prompt,
}: {
  part: Segment;
  options: MarkdownOptions;
  streaming: boolean;
  prompt: boolean;
}) {
  const t = useTranslation();
  switch (part.kind) {
    case "markdown":
      return <Prose text={part.text} math={options.math} prompt={prompt} />;
    case "code": {
      const fence = (
        <Fence language={part.language} meta={part.meta} code={part.code} open={part.open} options={options} />
      );
      return part.language === "ui" && !part.open && !prompt ? renderUiBlock(part.code, fence) : fence;
    }
    case "mermaid":
      return streaming || part.open ? (
        <Fence language="mermaid" meta="" code={part.code} open={part.open} options={options} />
      ) : (
        <MermaidDiagram key={part.code} source={part.code} />
      );
    case "math":
      return <MathView tex={part.tex} display />;
    case "details":
      return (
        <details open={part.open || undefined} className="rounded-control border border-border px-3 py-2">
          <summary className="cursor-pointer text-sm font-medium select-none">{part.summary || t("Details")}</summary>
          <div className="pt-2">
            <TranscriptMarkdown text={part.body} options={options} streaming={streaming} />
          </div>
        </details>
      );
  }
}

const REPLY_COMPONENTS: Components = { a: ReplyLink, code: InlineCode, table: Table };
const PROMPT_COMPONENTS: Components = { a: PromptLink, code: PromptCode, table: Table };

/** Inline math reaches the kit as a marked code span; with math off the text goes to the kit as it is. */
function Prose({ text, math, prompt }: { text: string; math: boolean; prompt: boolean }) {
  return (
    <Markdown
      text={math ? markInlineMath(text) : text}
      smooth={false}
      components={prompt ? PROMPT_COMPONENTS : REPLY_COMPONENTS}
    />
  );
}

/** A link cannot hold another one, so a path in the code of its words stays code. */
const InLink = createContext(false);

function ReplyLink({ href = "", children, className, ...props }: ComponentProps<"a">) {
  const link = (
    <a href={href} className={className} {...props}>
      <InLink value>{children}</InLink>
    </a>
  );
  if (href.startsWith("#")) return link;
  const chip = fileChip(plainText(children), href);
  if (chip) return <FileLink href={href} name={chip.name} lines={chip.lines} />;
  return (
    <Tip label={href} inProse className="max-w-[min(40rem,90vw)] break-all">
      {link}
    </Tip>
  );
}

function PromptLink(props: ComponentProps<"a">) {
  const mention = promptMention(props.href ?? "");
  return mention ? <MentionLink mention={mention} /> : <ReplyLink {...props} />;
}

function PromptCode(props: ComponentProps<"code">) {
  const spaces = typeof props.children === "string" ? markedSpaces(props.children) : null;
  if (spaces !== null) return <span className="whitespace-pre-wrap select-none">{spaces}</span>;
  return <InlineCode {...props} />;
}

function plainText(node: ReactNode): string {
  if (typeof node === "string" || typeof node === "number") return String(node);
  if (Array.isArray(node)) return node.map(plainText).join("");
  return isValidElement<{ children?: ReactNode }>(node) ? plainText(node.props.children) : "";
}

/** The kit's table, whose edge fades where more of it can be scrolled to (transcript.css). */
function Table(props: ComponentProps<"table">) {
  const host = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const region = host.current!.querySelector<HTMLElement>("[role='region']")!;
    const mark = () => {
      const hidden = region.scrollWidth - region.clientWidth;
      region.toggleAttribute("data-fade-start", region.scrollLeft > 1);
      region.toggleAttribute("data-fade-end", region.scrollLeft < hidden - 1);
    };
    const observer = new ResizeObserver(mark);
    observer.observe(region);
    observer.observe(region.firstElementChild!);
    region.addEventListener("scroll", mark, { passive: true });
    return () => {
      observer.disconnect();
      region.removeEventListener("scroll", mark);
    };
  }, []);
  return (
    <div ref={host} className="min-w-0">
      <MarkdownTable {...props} />
    </div>
  );
}

function InlineCode({ children, className, ...props }: ComponentProps<"code">) {
  const inLink = useContext(InLink);
  const math = typeof children === "string" ? markedMath(children) : null;
  if (math) return <MathView tex={math.tex} display={math.display} />;
  const path = inLink ? null : codePath(plainText(children));
  const chip = path && fileChip("", path);
  if (chip) return <FileLink href={path} name={chip.name} lines={chip.lines} />;
  return (
    <code
      className={cn("rounded-sm bg-foreground/6.5 px-[0.38em] py-[0.1em] font-mono text-[0.86em]", className)}
      onDoubleClick={selectCode}
      {...props}
    >
      {children}
    </code>
  );
}

/** The system's own double click stops at a space, a dot and a hyphen. */
export function selectCode({ currentTarget }: { currentTarget: Element }) {
  currentTarget.ownerDocument.getSelection()?.selectAllChildren(currentTarget);
}

/** The kit's code block, with the fence meta it reads (title=, {1,3-5}, startLine=, showLineNumbers), in T3 Code's
 * frame (transcript.css): the language's icon, or the fence's file name, and its buttons on a first line that stays in
 * view while a long block scrolls. Its copy takes the code alone, without line numbers. */
function Fence({
  language,
  meta,
  code,
  open,
  options,
}: Omit<Extract<Segment, { kind: "code" }>, "kind"> & { options: MarkdownOptions }) {
  const t = useTranslation();
  const title = /(?:title|filename)=(?:"([^"]+)"|'([^']+)'|(\S+))/.exec(meta);
  const start = /startLine=(\d+)/.exec(meta);
  const filename = title ? (title[1] ?? title[2] ?? title[3]) : undefined;
  const diff = language === "diff";
  return (
    <CodeViewerRoot
      code={code}
      language={diff ? ((filename && /\.([a-z0-9]+)$/i.exec(filename)?.[1]?.toLowerCase()) ?? "text") : language}
      diff={diff}
      streaming={open}
      filename={filename}
      startLine={start ? Number(start[1]) : undefined}
      lineNumbers={/\b(showLineNumbers|lineNumbers)\b/.test(meta) || Boolean(start) || undefined}
      defaultWrap={options.wordWrap}
      collapseAfter={0}
      className="transcript-code"
    >
      <CodeViewerHeader data-find-ignore="" className="transcript-code-header">
        <span className="inline-flex min-w-0 items-center gap-1.5 font-mono text-[0.6875rem]">
          {filename ? (
            <>
              <FileGlyph name={filename} />
              <span className="truncate">{filename}</span>
            </>
          ) : (
            <LanguageLabel language={language} />
          )}
        </span>
        <span role="toolbar" aria-label={t("Code block actions")} className="flex items-center gap-0.5">
          <FenceButtons command={open ? null : runnableCommand(language, code)} onRunCommand={options.onRunCommand} />
        </span>
      </CodeViewerHeader>
      <CodeViewerCode />
    </CodeViewerRoot>
  );
}

function FenceButtons({ command, onRunCommand }: { command: string | null } & Pick<MarkdownOptions, "onRunCommand">) {
  const t = useTranslation();
  const { state, actions } = useCodeViewer();
  return (
    <>
      <MessageButton
        label={t(state.wrap ? "Disable line wrap" : "Wrap lines")}
        icon="wrap-text"
        pressed={state.wrap}
        onClick={() => actions.setWrap(!state.wrap)}
      />
      {command !== null && onRunCommand && (
        <MessageButton label={t("Run in terminal")} icon="play" onClick={() => onRunCommand(command)} />
      )}
      <CopyButton label={t("Copy code")} copiedLabel={t("Copied")} text={state.copyValue} shownFor={1200} />
    </>
  );
}

const UNKNOWN_LANGUAGE = languageInfo("").icon;

/** The language's icon with its name in the tooltip, or the name of a language without one. */
function LanguageLabel({ language }: { language: string }) {
  const { mark, icon, extension } = languageInfo(language);
  if (!mark && icon === UNKNOWN_LANGUAGE) return <span className="truncate">{language || "text"}</span>;
  return (
    <Tip label={language}>
      <span role="img" aria-label={language} className="inline-flex shrink-0">
        {fileMark(`x.${extension}`) ? <FileGlyph name={`x.${extension}`} /> : <CodeViewerIcon className="size-3.5" />}
      </span>
    </Tip>
  );
}

/**
 * A formula. Its TeX is the element's text, so find, copy and a table's export read TeX; once a renderer is
 * installed the drawn formula lives in a shadow root, which leaves that text alone.
 */
export function MathView({ tex, display }: MathSpan) {
  const draw = useCallback(
    (host: HTMLElement | null) => {
      if (!host) return;
      let active = true;
      const fallback = () => host.shadowRoot?.replaceChildren(document.createElement("slot"));
      fallback();
      void import("./transcript-katex")
        .then(({ typeset }) => {
          if (active) typeset(host, tex, display);
        })
        .catch(() => {
          if (active) fallback();
        });
      return () => {
        active = false;
      };
    },
    [tex, display],
  );
  const Tag = display ? "div" : "span";
  return (
    <Tag
      ref={draw}
      role="math"
      aria-label={tex}
      data-tex={tex}
      data-display={display ? "" : undefined}
      className={cn(
        "font-mono text-[0.9em] text-foreground",
        display ? "block overflow-x-auto rounded-control bg-surface-muted px-3 py-2 whitespace-pre-wrap" : "inline",
      )}
    >
      {tex}
    </Tag>
  );
}

type Purifier = { sanitize(svg: string, options: object): Node };
let purifier: Purifier | null = null;

/** Diagrams come from the agent's text: pele escapes labels and has links and images off, and the sanitizer drops
 * anything that could navigate, run script or fetch, as T3 Code's MermaidDiagram does. */
function sanitize(svg: string) {
  return purifier!.sanitize(svg, {
    FORBID_ATTR: ["href", "xlink:href", "src", "srcset"],
    FORBID_TAGS: ["a", "image", "foreignObject", "style"],
    USE_PROFILES: { svg: true, svgFilters: true },
    RETURN_DOM_FRAGMENT: true,
  });
}

/** A `mermaid` fence drawn by pele, loaded on first use. A diagram that fails shows its error and its source. Keyed by
 * its source, so a changed diagram starts over. */
function MermaidDiagram({ source }: { source: string }) {
  const t = useTranslation();
  const host = useRef<HTMLSpanElement>(null);
  const [state, setState] = useState<{ status: "loading" | "drawn" } | { status: "failed"; message: string }>({
    status: "loading",
  });
  useEffect(() => {
    let live = true;
    let mounted: { destroy(): void } | null = null;
    const fail = (error: unknown) =>
      live &&
      setState({
        status: "failed",
        message: error instanceof Error ? error.message : msg("The diagram could not be rendered."),
      });
    void (async () => {
      try {
        const [pele, dompurify] = await Promise.all([import("pele/lazy"), import("dompurify")]);
        const text = source.trim();
        const type = pele.detectType(text);
        if (!type) throw new Error(msg("This is not a diagram type the renderer knows."));
        await pele.load(type);
        if (!live || !host.current) return;
        purifier ??= dompurify.default(window) as unknown as Purifier;
        mounted = pele.mount(host.current, text, {
          links: false,
          images: false,
          zoom: false,
          autoDirection: false,
          sanitize,
          onRender: () => live && setState({ status: "drawn" }),
          onError: fail,
        });
      } catch (error) {
        fail(error);
      }
    })();
    return () => {
      live = false;
      mounted?.destroy();
    };
  }, [source]);
  return (
    <div data-mermaid="" className="min-w-0 overflow-x-auto">
      <span ref={host} hidden={state.status === "failed"} className="flex w-full justify-center" />
      {state.status !== "drawn" && (
        <div className="flex flex-col gap-1">
          {state.status === "failed" ? (
            <p className="text-xs text-danger">{t("Unable to render diagram: {error}", { error: t(state.message) })}</p>
          ) : (
            <p className="text-xs text-secondary">{t("Drawing the diagram…")}</p>
          )}
          <pre className="overflow-x-auto rounded-md bg-surface-muted p-2 font-mono text-xs whitespace-pre-wrap">
            {source}
          </pre>
        </div>
      )}
    </div>
  );
}
