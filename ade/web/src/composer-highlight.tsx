// The Markdown of a draft as styled pieces, drawn behind the message field with the field's own metrics.
import { memo } from "react";
import { tokenize, type TokenKind } from "./composer-markdown";
import { chipOf, type ChipKind, type KnownMentions } from "./composer-mentions";
import { scanMentions } from "./composer-tokens";

/** A longer draft is shown without styles, so the field stays quick to type in. */
export const HIGHLIGHT_LIMIT = 20_000;

export type HighlightKind = Exclude<TokenKind, "file" | "thread" | "pull-request" | "skill"> | ChipKind;
export type HighlightToken = { kind: HighlightKind; text: string };

const isMention = (kind: TokenKind): kind is "file" | "thread" | "pull-request" | "skill" =>
  kind === "file" || kind === "thread" || kind === "pull-request" || kind === "skill";

/**
 * The pieces the layer draws: the tokens of the Markdown, each mention as the chip the window knows it for. A word
 * that only looks like a mention (`@alice`, `$HOME`) is text again.
 */
export function highlightTokens(text: string, known: KnownMentions = {}): HighlightToken[] {
  const pieces: HighlightToken[] = [];
  const push = (kind: HighlightKind, piece: string) => {
    const last = pieces.at(-1);
    if (kind === "text" && last?.kind === "text") last.text += piece;
    else pieces.push({ kind, text: piece });
  };
  for (const token of tokenize(text)) {
    if (!isMention(token.kind)) {
      push(token.kind, token.text);
      continue;
    }
    const mention = scanMentions(token.text)[0];
    const chip = mention ? chipOf({ kind: mention.kind, text: token.text, value: mention.value }, known) : null;
    push(chip ? chip.kind : "text", token.text);
  }
  return pieces;
}

/** The pieces as spans. Text has no span: the layer is mostly text, and a span per word would only cost. */
export const ComposerHighlight = memo(function ComposerHighlight({
  text,
  known,
}: {
  text: string;
  known?: KnownMentions;
}) {
  return (
    <>
      {highlightTokens(text, known).map((token, index) =>
        token.kind === "text" ? (
          token.text
        ) : (
          // The pieces of one text never reorder: the index is each one's place.
          <span key={index} data-md={token.kind}>
            {token.text}
          </span>
        ),
      )}
    </>
  );
});
