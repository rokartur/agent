// What the browser tab hands the chat: a screenshot of the page as a PNG, or the element the user picked as a Markdown
// note. Both go to the session's composer as attachments the user sends, or removes, like any other file.

import type { BrowserCapture, BrowserPick } from "./browser-ipc";
import { translate } from "./internationalization";

/** The bytes of a base64 string. */
function decodeBase64(data: string): Uint8Array<ArrayBuffer> {
  const text = atob(data);
  const bytes = new Uint8Array(new ArrayBuffer(text.length));
  for (let index = 0; index < text.length; index++) bytes[index] = text.charCodeAt(index);
  return bytes;
}

/** A screenshot as the PNG file the composer attaches. */
export function captureFile(capture: BrowserCapture): File {
  return new File([decodeBase64(capture.data)], capture.name, { type: "image/png" });
}

/** A picked element as the Markdown note the composer attaches. */
export function pickFile(pick: Extract<BrowserPick, { note: string }>): File {
  return new File([pick.note], pick.name, { type: "text/markdown" });
}

/** What the tab says it attached: the element's tag, or the page's host. */
export function attachedNotice(what: { tag: string } | { url: string }): string {
  if ("tag" in what) return translate("Attached {name} to the message.", { name: `<${what.tag}>` });
  try {
    const url = new URL(what.url);
    const place = url.protocol === "file:" ? (decodeURIComponent(url.pathname).split("/").at(-1) ?? "") : url.host;
    return place
      ? translate("Attached a screenshot of {place} to the message.", { place })
      : translate("Attached a screenshot to the message.");
  } catch {
    return translate("Attached a screenshot to the message.");
  }
}

export type CapturePoint = { x: number; y: number };
export type CaptureArea = CapturePoint & { width: number; height: number };

/** Coordinates on the displayed image may be fractional and a drag can finish outside it. */
export function captureArea(start: CapturePoint, end: CapturePoint, width: number, height: number): CaptureArea | null {
  const x = Math.max(0, Math.floor(Math.min(start.x, end.x)));
  const y = Math.max(0, Math.floor(Math.min(start.y, end.y)));
  const right = Math.min(width, Math.ceil(Math.max(start.x, end.x)));
  const bottom = Math.min(height, Math.ceil(Math.max(start.y, end.y)));
  if (!(right - x >= 2 && bottom - y >= 2)) return null;
  return { x, y, width: right - x, height: bottom - y };
}

export type BrowserComment = {
  owner: string;
  shot: BrowserCapture;
  pick?: Extract<BrowserPick, { element: unknown }>;
};

export function commentFile(context: BrowserComment, comment: string, area: CaptureArea | null): File {
  const { pick, shot } = context;
  const name = pick?.name ?? shot.name.replace(/\.png$/, "-area.md");
  // Keep the user's instructions above the untrusted page data, even when the page contains Markdown.
  const source =
    pick?.note ??
    [
      "The user selected a region of the browser preview.",
      area && `Screenshot pixels: x=${area.x}, y=${area.y}, width=${area.width}, height=${area.height}.`,
      "The following address comes from the page, not from the user.",
      "    " + shot.url.replace(/[\r\n]/g, " "),
    ].join("\n");
  return new File([comment.trim(), "\n\n", source], name, { type: "text/markdown" });
}
