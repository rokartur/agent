import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { FileGlyph } from "./file-glyph";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { sessions } from "./ipc";
import type { PromptMention } from "./prompt-markdown";
import { Tip } from "./tooltip";

/** A link to a file whose words only name it: the file's icon, its name and the lines, as T3 Code's file chip. */
export function FileLink({ href, name, lines = "" }: { href: string; name: string; lines?: string }) {
  return (
    <Tip label={href} inProse className="max-w-[min(40rem,90vw)] font-mono break-all">
      <a href={href} className="transcript-chip" data-chip="file">
        <FileGlyph name={name} />
        <span>{name + lines}</span>
      </a>
    </Tip>
  );
}

/** A mention in a prompt, where the user wrote it. */
export function MentionLink({ mention }: { mention: PromptMention }) {
  if (mention.kind === "file") return <FileLink href={mention.value} name={mention.label} />;
  if (mention.kind === "session") return <SessionLink id={mention.value} />;
  return (
    <span className="transcript-chip" data-chip={mention.kind}>
      <Icon name={mention.kind === "secret" ? "key-round" : "book-open"} className="size-3.5" />
      <span>{mention.label}</span>
    </span>
  );
}

function SessionLink({ id }: { id: string }) {
  const t = useTranslation();
  const { data, isSuccess } = useQuery({
    queryKey: ["sessions"],
    queryFn: sessions,
    staleTime: 30_000,
    select: (items) => items.find((item) => item.id === id),
  });
  const face = (label: ReactNode) => (
    <>
      <Icon name="inbox" className="size-3.5" />
      <span>{label}</span>
    </>
  );
  if (!data)
    return (
      <span className="transcript-chip" data-chip="session" data-unavailable={isSuccess ? "" : undefined}>
        {face(t(isSuccess ? "Thread unavailable" : "Thread"))}
      </span>
    );
  return (
    <a href={`ade://session/${id}`} className="transcript-chip" data-chip="session">
      {face(data.title || t("Thread"))}
    </a>
  );
}
