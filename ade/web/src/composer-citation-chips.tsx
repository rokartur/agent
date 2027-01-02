// The quotes of the draft as chips over the message field, after T3 Code's `AssistantCitationChip.tsx` and the
// "Replying to" banner of `ChatComposer.tsx` at 3f4e5a2: the chip leads back to what it quotes, its pencil opens the
// comment on the quote, and its close button takes the quote out of the draft.
import { useMemo } from "react";
import { ChipItem, useOtherCount } from "./composer-chips";
import { quotesOf, type CitedQuote, type QuoteSource } from "./composer-citations";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

type ChipProps = {
  quote: CitedQuote;
  /** Shows the quoted text where it was said. Without it the chip is not a button. */
  onOpen?: (quote: CitedQuote) => void;
  /** Opens the comment on the quote, beside its chip. */
  onComment: (quote: CitedQuote, chip: DOMRect) => void;
  /** Takes the quote out of the draft. */
  onRemove: (quote: CitedQuote) => void;
};

const ACTION =
  "press inline-flex size-4 shrink-0 items-center justify-center rounded-sm hover:bg-hover hover:text-foreground";

export function CitationChip({ quote, onOpen, onComment, onRemove }: ChipProps) {
  const t = useTranslation();
  const reply = quote.source.reply === true;
  const { label } = quote;
  // The same glyphs as "Cite" and "Reply to this response" in the thread.
  const face = (
    <>
      <Icon name={reply ? "message-circle" : "quote"} className="size-3.5 shrink-0" />
      {reply && <span className="shrink-0 text-muted">{t("Replying to")}</span>}
      <span dir="auto" className="min-w-0 truncate">
        {label}
      </span>
    </>
  );
  const comment = quote.commented ? t("Edit citation comment") : t("Add comment to citation");
  return (
    <span
      data-chip="citation"
      data-reply={reply ? "" : undefined}
      className="composer-chip inline-flex h-6 max-w-72 min-w-0 items-center gap-1 rounded-md bg-selected px-2 align-middle text-xs text-secondary"
    >
      {onOpen ? (
        <button
          type="button"
          aria-label={
            reply
              ? t("Go to the response this replies to: {label}", { label })
              : t("View cited assistant text: {label}", { label })
          }
          className="press inline-flex min-w-0 items-center gap-1 hover:text-foreground"
          onClick={() => onOpen(quote)}
        >
          {face}
        </button>
      ) : (
        face
      )}
      {/* A reply is answered by the message itself: only a citation takes a comment. */}
      {!reply && (
        <button
          type="button"
          aria-label={`${comment}: ${label}`}
          title={comment}
          className={ACTION}
          onClick={(event) => onComment(quote, event.currentTarget.closest("[data-chip]")!.getBoundingClientRect())}
        >
          <Icon name="pencil" className="size-3" />
        </button>
      )}
      <button
        type="button"
        aria-label={reply ? t("Cancel reply") : t("Remove citation: {label}", { label })}
        title={reply ? t("Cancel reply") : t("Remove citation")}
        className={`-me-1 ${ACTION}`}
        onClick={() => onRemove(quote)}
      >
        <Icon name="close" className="size-3" />
      </button>
    </span>
  );
}

/** The quotes of the draft whose source the window knows, over the field, in the order they are written. */
export function CitationsRow({
  text,
  sourceOf,
  canOpen,
  onOpen,
  onComment,
  onRemove,
}: {
  text: string;
  /** Where the quote with these lines came from, or null. One function for the life of the row. */
  sourceOf: (markdown: string) => QuoteSource | null;
  /** Whether the window can show where this quote came from. */
  canOpen: (quote: CitedQuote) => boolean;
  onOpen: (quote: CitedQuote) => void;
  onComment: ChipProps["onComment"];
  onRemove: (quote: CitedQuote) => void;
}) {
  const t = useTranslation();
  const quotes = useMemo(() => quotesOf(text, sourceOf), [text, sourceOf]);
  const when = useOtherCount(quotes.length);
  if (quotes.length === 0) return null;
  return (
    <ul
      data-slot="composer-citations"
      aria-label={t("Quotes")}
      className="order-first flex min-w-0 basis-full flex-wrap gap-1 px-1 pb-1"
    >
      {quotes.map((quote, index) => (
        // Two quotes of the same lines are two chips.
        <ChipItem
          key={`${quote.markdown} ${quotes.slice(0, index).filter((one) => one.markdown === quote.markdown).length}`}
          when={when}
        >
          <CitationChip
            quote={quote}
            onOpen={canOpen(quote) ? onOpen : undefined}
            onComment={onComment}
            onRemove={onRemove}
          />
        </ChipItem>
      ))}
    </ul>
  );
}
