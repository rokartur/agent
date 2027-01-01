import { openLink } from "./ipc";
import { notify } from "./add-project-toasts";
import { useTranslation } from "./internationalization";
import { panelLinks } from "./transcript-links";

/** Plain text with its web addresses as links. Without `session` a click is left to the parent, as in the transcript. */
export function PanelText({ text, session }: { text: string; session?: string }) {
  const t = useTranslation();
  const links = panelLinks(text);
  if (!links.length) return text;
  let offset = 0;
  const parts = [];
  for (const { start, url } of links) {
    parts.push(
      text.slice(offset, start),
      <a
        key={start}
        href={url}
        className="text-accent-ink underline"
        onClick={(event) => {
          if (session === undefined) return;
          event.preventDefault();
          void openLink(session, url).catch(() => notify({ type: "warning", title: t("Could not open this link.") }));
        }}
      >
        {url}
      </a>,
    );
    offset = start + url.length;
  }
  return (
    <>
      {parts}
      {text.slice(offset)}
    </>
  );
}
