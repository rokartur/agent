// What the browser tab hands the chat: a screenshot of the page as a PNG, or the element the user picked as a Markdown
// note. Both go to the session's composer as attachments the user sends, or removes, like any other file.

import type { BrowserCapture, BrowserPick } from "./browser-ipc";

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
  if ("tag" in what) return `Attached <${what.tag}> to the message.`;
  try {
    const url = new URL(what.url);
    const place = url.protocol === "file:" ? (decodeURIComponent(url.pathname).split("/").at(-1) ?? "") : url.host;
    return place ? `Attached a screenshot of ${place} to the message.` : "Attached a screenshot to the message.";
  } catch {
    return "Attached a screenshot to the message.";
  }
}
