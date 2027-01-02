// The composer at rest in a narrow view: one row that shows the draft and opens the composer, after T3 Code's
// collapsed mobile composer (`ChatComposer.tsx`, `CollapsedComposerPromptPreview.tsx`) at 3f4e5a2.
import { useLayoutEffect, useRef, type ReactNode, type RefObject } from "react";
import { isWatched } from "./coming";
import { PromptText } from "./composer-chips";
import type { KnownMentions } from "./composer-mentions";
import { useTranslation } from "./internationalization";
import { ease, ms, play } from "./motion";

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
  /** The send button the open composer has: Send, Stop or Resume. */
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

/** The box, its text and its round button, in either shape. */
const PARTS = [
  '[data-slot="prompt-input"]',
  ".composer-collapsed > button, .composer-editor",
  ':is(.composer-collapsed, .composer-send-group) > [data-slot="prompt-input-submit"]',
];
/** What only the open composer has. */
const EXTRAS = [
  '[data-slot="prompt-input-tools"]',
  '.composer-send-group > :not([data-slot="prompt-input-submit"], [data-slot="tooltip-content"])',
  '.composer-pickers > span > :not([data-slot="tooltip-content"])',
].join();

/** The row and the open composer are one box that changes its shape: T3's `useComposerRestingTransition`, by transform
 * alone. The field takes the keys from the first frame. */
export function usePillMotion(composer: RefObject<HTMLElement | null>, collapsed: boolean) {
  const last = useRef({ collapsed, boxes: [] as (DOMRect | undefined)[] });
  // Read while rendering: afterwards the page is already the other shape.
  if (last.current.collapsed !== collapsed)
    last.current = {
      collapsed,
      boxes: composer.current ? partsOf(composer.current).map((part) => part?.getBoundingClientRect()) : [],
    };
  useLayoutEffect(() => {
    const node = composer.current!;
    const was = last.current.boxes;
    if (!was[0] || !isWatched(node)) return;
    const parts = partsOf(node);
    const is = parts.map((part) => part?.getBoundingClientRect());
    const move = (part: HTMLElement, x: number, y: number) =>
      play(part, [{ transform: `translate(${x}px, ${y}px)` }, { transform: "none" }], {
        duration: ms.travel,
        ease: ease.drawer,
      });
    const rise = was[0].top - is[0]!.top;
    move(node, 0, rise);
    for (const at of [1, 2])
      if (was[at] && is[at]) move(parts[at]!, was[at].left - is[at].left, was[at].top - is[at].top - rise);
    if (!collapsed)
      for (const extra of node.querySelectorAll(EXTRAS))
        play(extra, [{ opacity: 0 }, { opacity: 1 }], {
          duration: ms.spring,
          ease: ease.standard,
          delay: ms.exit,
        });
  }, [composer, collapsed]);
}

const partsOf = (composer: HTMLElement) =>
  PARTS.map((part) => [...composer.querySelectorAll<HTMLElement>(part)].find((one) => one.getClientRects().length));
