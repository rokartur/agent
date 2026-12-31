// The composer at rest in a narrow view: one row that shows the draft and opens the composer, after T3 Code's
// collapsed mobile composer (`ChatComposer.tsx`, `CollapsedComposerPromptPreview.tsx`) at 3f4e5a2.
import type { ReactNode } from "react";
import { PromptText } from "./composer-chips";
import type { KnownMentions } from "./composer-mentions";
import { useTranslation } from "./internationalization";

export function CollapsedComposer({
  text,
  placeholder,
  known,
  action,
  onExpand,
}: {
  text: string;
  /** What an empty composer says: the placeholder, or the prompt it suggests. */
  placeholder: string;
  known: KnownMentions;
  /** The round button the open composer has: Send, Stop or Resume. */
  action: ReactNode;
  onExpand: () => void;
}) {
  const t = useTranslation();
  const draft = text.trim() !== "";
  return (
    <div data-slot="composer-collapsed" className="composer-collapsed">
      <button
        type="button"
        aria-label={t("Expand composer")}
        data-empty={draft ? undefined : ""}
        className="min-w-0 flex-1 truncate bg-transparent p-0 text-start text-sm data-empty:text-muted"
        // The click opens the composer and puts the caret in it; taking the focus here first would lose it again.
        onPointerDown={(event) => event.preventDefault()}
        onClick={onExpand}
      >
        {/* The chips are drawn inert: a button cannot hold another. */}
        {draft ? <PromptText text={text} known={known} /> : <span dir="auto">{placeholder}</span>}
      </button>
      {action}
    </div>
  );
}
