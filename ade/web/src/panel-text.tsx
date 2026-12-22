import { openLink } from "./ipc";
import { notify } from "./add-project-toasts";
import { panelLinks } from "./transcript-links";

export function PanelText({ text, session }: { text: string; session: string }) {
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
        className="text-primary underline"
        onClick={(event) => {
          event.preventDefault();
          void openLink(session, url).catch(() => notify({ type: "warning", title: "Could not open this link." }));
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
