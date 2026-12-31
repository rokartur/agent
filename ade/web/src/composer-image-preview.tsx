import { usePromptInput } from "@rokartur/ui/prompt-input";
import { lazy, Suspense, useLayoutEffect, useState } from "react";
import { createPortal } from "react-dom";
import { cn } from "cn";
import { Lightbox } from "./media-view";

const AttachedFile = lazy(() => import("./attached-file"));

/** Opens a file of the draft from its card: a picture as a sent one opens, any other as text. The library's strip has
 * a preview only for pasted text, so the button is put into every other card. */
export function FilePreviews() {
  const { files, t, textareaRef } = usePromptInput("FilePreviews");
  const [cards, setCards] = useState<Element[]>([]);
  const [open, setOpen] = useState<string | null>(null);
  useLayoutEffect(() => {
    const strip = textareaRef.current?.form?.querySelector('[data-slot="prompt-input-attachments"]');
    // Mentions come first in the strip; the files close it.
    const all = files.length
      ? [...(strip?.querySelectorAll('[data-slot="attachment"]') ?? [])].slice(-files.length)
      : [];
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
      {shown?.preview && <Lightbox src={shown.preview} name={shown.name} onClose={() => setOpen(null)} />}
      {shown && !shown.preview && (
        <Suspense fallback={null}>
          <AttachedFile file={shown.file} close={() => setOpen(null)} />
        </Suspense>
      )}
    </>
  );
}
