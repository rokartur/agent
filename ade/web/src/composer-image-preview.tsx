import { usePromptInput } from "@rokartur/ui/prompt-input";
import { lazy, Suspense, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";
import { cn } from "cn";
import { glide, isWatched, leaves, placesOf, type Places } from "./coming";
import { ease, ms, play } from "./motion";
import { Lightbox } from "./media-view";

const AttachedFile = lazy(() => import("./attached-file"));

/** Opens a file of the draft from its card: a picture as a sent one opens, any other as text. The library's strip has
 * a preview only for pasted text, so the button is put into every other card. */
export function FilePreviews() {
  const { files, t, textareaRef } = usePromptInput("FilePreviews");
  const [cards, setCards] = useState<HTMLElement[]>([]);
  const [open, setOpen] = useState<string | null>(null);
  const settle = useCardMotion(files.map((file) => file.id).join(" "), cards);
  useLayoutEffect(() => {
    const strip = textareaRef.current?.form?.querySelector('[data-slot="prompt-input-attachments"]');
    // Mentions come first in the strip; the files close it.
    const all = files.length
      ? [...(strip?.querySelectorAll<HTMLElement>('[data-slot="attachment"]') ?? [])].slice(-files.length)
      : [];
    settle(all);
    setCards((old) => (old.length === all.length && old.every((card, ix) => card === all[ix]) ? old : all));
  }, [files, textareaRef]);
  const shown = files.find((file) => file.id === open);
  return (
    <>
      {cards.length === files.length &&
        files.map(
          (file, ix) =>
            !file.pasted &&
            createPortal(
              <button
                type="button"
                data-slot="attachment-trigger"
                aria-label={t.preview(file.name)}
                className={cn("absolute inset-0 z-10 rounded-[inherit]", file.preview && "cursor-zoom-in")}
                onClick={() => setOpen(file.id)}
              />,
              cards[ix],
              file.id,
            ),
        )}
      {shown?.preview && (
        <Lightbox key={shown.id} src={shown.preview} name={shown.name} onClose={() => setOpen(null)} />
      )}
      {shown && !shown.preview && (
        <Suspense fallback={null}>
          <AttachedFile file={shown.file} close={() => setOpen(null)} />
        </Suspense>
      )}
    </>
  );
}

/** The cards come, close up and go as the files change. They are the library's own, so where they stand is read while
 * the change is rendered: afterwards the page has the new ones. The answer is called with those. */
function useCardMotion(ids: string, cards: HTMLElement[]) {
  const before = useRef({ ids, places: undefined as Places | undefined, going: new Map<HTMLElement, () => void>() });
  if (before.current.ids !== ids) {
    const shown = cards.filter(isWatched);
    before.current = {
      ids,
      places: shown[0] && placesOf(shown[0].parentElement!, shown),
      going: new Map(shown.map((card) => [card, leaves(card, { scale: 0.9 })])),
    };
  }
  return (now: HTMLElement[]) => {
    const { places, going } = before.current;
    before.current = { ids, places: undefined, going: new Map() };
    for (const [card, go] of going) if (!card.isConnected) go();
    if (now[0] && places) glide(now[0].parentElement!, places);
    for (const card of now)
      if (!cards.includes(card) && isWatched(card))
        play(
          card,
          [
            { opacity: 0, scale: 0.9 },
            { opacity: 1, scale: 1 },
          ],
          { duration: ms.standard, ease: ease.spring },
        );
  };
}
