import { pastePreview } from "./composer-pastes";
import { useTranslation } from "./internationalization";

/** The first lines of the paste whose tag the caret is at, over the message field. */
export function PastePreview({ text }: { text: string }) {
  const t = useTranslation();
  const { lines, more } = pastePreview(text);
  return (
    <div role="note" aria-label={t("Pasted text")} className="composer-paste-preview">
      <pre>{lines.join("\n")}</pre>
      {more > 0 && <p>{t("… {count} more lines", { count: more })}</p>}
      <p>{t("Paste again or double-click the tag to expand")}</p>
    </div>
  );
}
