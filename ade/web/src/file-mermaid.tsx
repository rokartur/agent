import DOMPurify from "dompurify";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useEffect, useState } from "react";
import { useTranslation } from "./internationalization";
import { onThemePainted } from "./theme";

const unsupported =
  /%%\s*\{|^\s*---|<[/!a-z?]|@\s*\{|\b(?:img|image)\s*:|url\s*\(|@import|(?:https?|data|file|blob):/im;

function asImage(source: string) {
  const clean = DOMPurify.sanitize(source, {
    RETURN_DOM_FRAGMENT: true,
    USE_PROFILES: { svg: true, svgFilters: true },
    FORBID_TAGS: [
      "a",
      "image",
      "foreignObject",
      "script",
      "style",
      "animate",
      "animateMotion",
      "animateTransform",
      "set",
    ],
    FORBID_ATTR: ["href", "xlink:href", "src", "srcset"],
  });
  const diagram = clean?.querySelector("svg");
  if (!diagram) throw new Error("Invalid diagram");
  const colors = getComputedStyle(document.documentElement);
  for (const [key, token] of Object.entries({
    bg: "surface",
    fg: "foreground",
    line: "foreground",
    surface: "surface-muted",
    border: "border",
    accent: "accent",
    muted: "secondary",
  })) {
    diagram.style.setProperty("--pele-" + key, colors.getPropertyValue("--color-" + token));
  }
  diagram.style.maxWidth = "none";
  const data = new XMLSerializer().serializeToString(diagram);
  return URL.createObjectURL(new Blob([data], { type: "image/svg+xml" }));
}

/** The file is never mounted as live SVG. A generated, sanitized image is inert. */
export default function FileMermaid({ text }: { text: string }) {
  const t = useTranslation();
  const [url, setUrl] = useState<string>();
  const [problem, setProblem] = useState("");
  const [expanded, setExpanded] = useState(false);
  useEffect(() => {
    setProblem("");
    setUrl(undefined);
    setExpanded(false);
    if (unsupported.test(text)) {
      setProblem(
        "This diagram includes resources, markup or custom configuration. Show Mermaid source to inspect it safely.",
      );
      return;
    }
    const worker = new Worker(new URL("./file-mermaid.worker.ts", import.meta.url), { type: "module" });
    let release: (() => void) | undefined;
    let current: string | undefined;
    const finish = () => {
      clearTimeout(timer);
      worker.terminate();
    };
    const fail = () => {
      finish();
      setProblem("Unable to render the diagram. Show Mermaid source to review or simplify it.");
    };
    const timer = setTimeout(fail, 6000);
    worker.addEventListener("error", fail);
    worker.onmessage = ({ data }: MessageEvent<string | null>) => {
      finish();
      if (!data) return fail();
      const redraw = () => {
        try {
          const next = asImage(data);
          if (current) URL.revokeObjectURL(current);
          setUrl(next);
          current = next;
        } catch {
          fail();
        }
      };
      redraw();
      release = onThemePainted(redraw);
    };
    worker.postMessage(text);
    return () => {
      finish();
      release?.();
      if (current) URL.revokeObjectURL(current);
    };
  }, [text]);
  if (problem)
    return (
      <p role="alert" className="p-6 text-xs text-secondary">
        {t(problem)}
      </p>
    );
  if (!url)
    return (
      <p role="status" className="p-6 text-xs text-secondary">
        {t("Rendering diagram…")}
      </p>
    );
  return (
    <div data-file-preview="mermaid" className="min-h-0 flex-1 overflow-auto p-6">
      <button
        type="button"
        aria-label={t("Expand diagram")}
        className="press block max-w-full cursor-zoom-in rounded-control"
        onClick={() => setExpanded(true)}
      >
        <img
          src={url}
          alt={t("Mermaid diagram")}
          className="max-w-full"
          onError={() => setProblem("Unable to display this diagram. Show Mermaid source to inspect it.")}
        />
      </button>
      {expanded && (
        <Dialog open onOpenChange={setExpanded}>
          <DialogPopup className="max-h-[94vh] max-w-[94vw] w-max">
            <DialogHeader title={t("Mermaid diagram")} />
            <DialogBody
              tabIndex={0}
              role="group"
              aria-label={t("Expanded diagram")}
              className="max-h-[78vh] overflow-auto"
            >
              <img src={url} alt={t("Mermaid diagram")} className="max-w-none" />
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
    </div>
  );
}
