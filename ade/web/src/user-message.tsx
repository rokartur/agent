import { cn } from "cn";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { useTranslation } from "./internationalization";
import { ease, ms, play } from "./motion";
import { SentAttachments } from "./sent-attachments";
import { promptComments } from "./thread";
import { TranscriptMarkdown, type MarkdownOptions } from "./transcript-markdown";
import { TALL } from "./unfold";
import { MoreChevron } from "./work-row";

/** The 22rem from which T3 Code folds a prompt. */
const FOLD_AT = 352;

/** A prompt as T3 Code's user message row draws it: what was attached, then the text in its bubble. */
export function UserMessage({
  cwd,
  text,
  attachments,
  markdown,
  open,
  onFold,
}: {
  cwd?: string;
  text: string;
  attachments: string[];
  markdown: MarkdownOptions;
  open: boolean;
  onFold: () => void;
}) {
  const written = text.trim() !== "";
  const bubble = useRef<HTMLDivElement>(null);
  const folded = useRef(0);
  const fold = () => {
    if (!open) folded.current = bubble.current!.offsetHeight;
    onFold();
  };
  useLayoutEffect(() => {
    const node = bubble.current;
    if (!open || !folded.current || !node) return;
    const hidden = node.offsetHeight - folded.current;
    folded.current = 0;
    if (hidden > TALL) return;
    play(
      node,
      [{ clipPath: `inset(0 0 ${hidden}px round 0 0 1rem 1rem)` }, { clipPath: "inset(0 round 0 0 1rem 1rem)" }],
      {
        duration: ms.spring,
        ease: ease.spring,
      },
    );
  }, [open]);
  return (
    <div className="ms-auto flex w-full max-w-[80%] flex-col items-end gap-1">
      {attachments.length > 0 && <SentAttachments paths={attachments} cwd={cwd} textBelow={written} />}
      {written && (
        <div
          ref={bubble}
          className={cn(
            "relative max-w-full min-w-0 rounded-surface bg-(--transcript-message-surface) p-3 text-foreground",
            attachments.length > 0 && "rounded-tr-md",
          )}
        >
          <Foldable open={open} onFold={fold}>
            <Words text={text} markdown={markdown} />
          </Foldable>
        </div>
      )}
    </div>
  );
}

function Words({ text, markdown }: { text: string; markdown: MarkdownOptions }) {
  const t = useTranslation();
  const comments = promptComments(text);
  if (!comments)
    return (
      <div className="transcript-markdown transcript-prompt">
        <TranscriptMarkdown text={text} options={markdown} prompt />
      </div>
    );
  return (
    <div className="flex flex-col gap-2 text-sm leading-[1.625] [overflow-wrap:anywhere]">
      <p className="text-xs text-secondary">{t("Review comments")}</p>
      {comments.map(([anchor, comment], ix) => (
        <div key={ix}>
          <p className="font-mono text-xs text-secondary">{anchor}</p>
          <p className="whitespace-pre-wrap">{comment}</p>
        </div>
      ))}
    </div>
  );
}

function Foldable({ open, onFold, children }: { open: boolean; onFold: () => void; children: React.ReactNode }) {
  const t = useTranslation();
  const content = useRef<HTMLDivElement>(null);
  const [tall, setTall] = useState(false);
  useEffect(() => {
    const observer = new ResizeObserver(([entry]) => setTall(entry.contentRect.height >= FOLD_AT));
    observer.observe(content.current!);
    return () => observer.disconnect();
  }, []);
  return (
    <>
      <div className={cn("min-w-0", tall && !open && "transcript-folded")}>
        <div ref={content}>{children}</div>
      </div>
      {tall && (
        <div data-find-ignore="" className="mt-1.5 flex justify-end">
          <button type="button" aria-expanded={open} onClick={onFold} className="transcript-small-button">
            {t(open ? "Show less" : "Show full message")}
            <MoreChevron open={open} />
          </button>
        </div>
      )}
    </>
  );
}
