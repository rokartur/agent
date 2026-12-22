// Links in a reply (CHAT-49, CHAT-50). A click hands the link to `onLink`, Rust's `open_link`: a web or mail link
// opens in the browser, a session link in the window, and a path resolves against the session's folder there, where
// a document opens in its app and any other file only shows in Finder. A script or data link opens nothing.

export type LinkKind = "web" | "mail" | "session" | "file" | "app" | "anchor" | "blocked";

const BLOCKED = new Set(["javascript", "vbscript", "data", "blob"]);

/** What a link in a reply points at. Control characters and spaces a parser would drop count for nothing, so
 * `java\nscript:` is a script link too. */
export function linkKind(href: string): LinkKind {
  const compact = withoutControls(href);
  if (compact === "") return "blocked";
  if (compact.startsWith("#")) return "anchor";
  // A drive letter is a Windows path, not a scheme.
  if (/^[a-z]:[\\/]/i.test(compact)) return "file";
  const scheme = /^([a-z][a-z0-9+.-]*):/i.exec(compact)?.[1].toLowerCase();
  if (scheme === undefined) return compact.startsWith("//") ? "web" : "file";
  if (BLOCKED.has(scheme)) return "blocked";
  if (scheme === "http" || scheme === "https") return "web";
  if (scheme === "mailto") return "mail";
  if (scheme === "file") return "file";
  if (compact.toLowerCase().startsWith("ade://session/")) return "session";
  return "app";
}

/** `text` without C0 and C1 control characters and spaces, which a URL parser skips. */
function withoutControls(text: string) {
  let kept = "";
  for (const char of text) {
    const code = char.codePointAt(0)!;
    if (code > 0x20 && (code < 0x7f || code > 0x9f)) kept += char;
  }
  return kept;
}

/** The URL a web link opens: a scheme-relative one on https, as T3 Code's link menu reads it. */
export function webUrl(href: string) {
  const trimmed = href.trim();
  return trimmed.startsWith("//") ? `https:${trimmed}` : trimmed;
}

export type LinkAction = "open-in-browser" | "open-external" | "copy-link";

/** T3 Code's `externalLinkContextMenu`: only an http or https link has the menu; the integrated browser only when
 * the window has one. */
export function linkMenu(href: string, integrated: boolean): { action: LinkAction; label: string }[] {
  if (linkKind(href) !== "web") return [];
  const items: { action: LinkAction; label: string }[] = [];
  if (integrated) items.push({ action: "open-in-browser", label: "Open in integrated browser" });
  items.push({ action: "open-external", label: "Open in system browser" });
  items.push({ action: "copy-link", label: "Copy Link" });
  return items;
}

/** What a click on `href` hands to `onLink`, or null when it opens nothing. An anchor stays in the reply. */
export function clickTarget(href: string) {
  const kind = linkKind(href);
  if (kind === "blocked" || kind === "anchor") return null;
  return kind === "web" ? webUrl(href) : href.trim();
}

/** Plain command output preserves all punctuation. Match the terminal's split_link boundaries. */
export function panelLinks(text: string) {
  const links: { start: number; url: string }[] = [];
  for (const match of text.matchAll(/https?:\/\/[^\s<>"'`]+/g)) {
    const raw = match[0];
    let closing = 0;
    for (const char of raw) closing += char === ")" ? 1 : char === "(" ? -1 : 0;
    let end = raw.length;
    while (end && (".,;:!?".includes(raw[end - 1]) || (raw[end - 1] === ")" && closing-- > 0))) end--;
    const url = raw.slice(0, end);
    if (URL.canParse(url)) links.push({ start: match.index, url });
  }
  return links;
}
