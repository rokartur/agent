import { usePromptInput } from "@rokartur/ui/prompt-input";
import { useLayoutEffect, useState } from "react";
import { createPortal } from "react-dom";
import { Lightbox } from "./media-view";

/** Opens a picture of the draft from its thumbnail, as a sent one opens. The library's strip has a preview only for
 * pasted text, so the button is put into each picture's card. */
export function ImagePreviews() {
  const { files, t, textareaRef } = usePromptInput("ImagePreviews");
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
            file.preview &&
            createPortal(
              <button
                type="button"
                data-slot="attachment-trigger"
                aria-label={t.preview(file.name)}
                className="absolute inset-0 z-10 cursor-zoom-in rounded-[inherit]"
                onClick={() => setOpen(file.id)}
              />,
              cards[ix],
              file.id,
            ),
        )}
      {shown?.preview && <Lightbox src={shown.preview} name={shown.name} onClose={() => setOpen(null)} />}
    </>
  );
}
