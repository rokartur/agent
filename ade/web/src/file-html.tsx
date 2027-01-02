import DOMPurify from "dompurify";
import { useMemo } from "react";
import { useTranslation } from "./internationalization";

// Keep the policy in front of every byte from the file, including malformed heads.
const policy =
  "default-src 'none'; base-uri 'none'; form-action 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; media-src data:";

export function localImagePaths(text: string) {
  const source = document.createElement("template");
  source.innerHTML = text;
  const paths = new Set<string>();
  for (const img of source.content.querySelectorAll("img[src]")) {
    const value = img.getAttribute("src") ?? "";
    if (
      !value ||
      value.length > 4096 ||
      value.startsWith("//") ||
      value.includes("\\") ||
      value.includes(":") ||
      !/\.(png|jpe?g|gif|webp)$/i.test(value)
    )
      continue;
    paths.add(value);
    if (paths.size === 12) break;
  }
  return [...paths];
}

export function inertDocument(text: string, theme?: "light" | "dark", images?: Record<string, string>) {
  // Template contents live in a disconnected document. Remove all navigation and
  // fetch targets before the sanitized markup ever reaches a browsing context.
  const source = document.createElement("template");
  source.innerHTML = text;
  for (const node of source.content.querySelectorAll("[src]")) {
    const raw = node.getAttribute("src") ?? "";
    if (images && node.localName === "img" && Object.hasOwn(images, raw)) node.setAttribute("src", images[raw]);
    if (!/^data:(?:image|video|audio)\//i.test(node.getAttribute("src") ?? "")) node.removeAttribute("src");
  }
  const clean = DOMPurify.sanitize(source.content, {
    USE_PROFILES: { html: true, svg: true, mathMl: true },
    FORBID_TAGS: [
      "script",
      "iframe",
      "frame",
      "object",
      "embed",
      "portal",
      "base",
      "link",
      "meta",
      "form",
      "input",
      "button",
      "textarea",
      "select",
      "foreignObject",
      "template",
    ],
    FORBID_ATTR: [
      "autoplay",
      "srcset",
      "background",
      "poster",
      "action",
      "formaction",
      "ping",
      "href",
      "xlink:href",
      "srcdoc",
      "target",
      "download",
    ],
  });
  return (
    '<!doctype html><html><head><meta http-equiv="Content-Security-Policy" content="' +
    policy +
    '">' +
    (theme
      ? `<style>:root{color-scheme:${theme}}body{color:CanvasText;background:Canvas}img,svg,video{max-width:100%}</style>`
      : "") +
    "</head><body>" +
    clean +
    "</body></html>"
  );
}

/** No scripts, forms, outgoing links or access to the application origin. */
export default function FileHtml({ title, text }: { title: string; text: string }) {
  const t = useTranslation();
  const html = useMemo(() => {
    try {
      return inertDocument(text);
    } catch {
      return null;
    }
  }, [text]);
  if (html === null)
    return (
      <p role="alert" className="p-4 text-sm text-danger">
        {t("This HTML file could not be displayed safely. Open its source to inspect it.")}
      </p>
    );
  return (
    <iframe
      data-file-preview="html"
      title={title}
      sandbox=""
      referrerPolicy="no-referrer"
      srcDoc={html}
      className="min-h-0 w-full flex-1 border-0 bg-white"
    />
  );
}
