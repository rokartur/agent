import {
  AnnotationMode,
  TextLayer,
  type PDFDocumentProxy,
  type PDFPageProxy,
  type RenderTask,
} from "pdfjs-dist/legacy/build/pdf.mjs";
import { useEffect, useRef, useState } from "react";
import { openLink } from "./ipc";
import { canvasScale, validLink } from "./pdf-model";
import { findPattern } from "./file-preview-find";
import { useTranslation } from "./internationalization";
import "./pdf-page.css";

type Box = { left: number; top: number; width: number; height: number };
type Link = Box & ({ href: string } | { page: number });

async function links(pdf: PDFDocumentProxy, index: number, width: number): Promise<Link[]> {
  const page = await pdf.getPage(index + 1);
  const items = await page.getAnnotations({ intent: "display" });
  const viewport = page.getViewport({ scale: width / page.getViewport({ scale: 1 }).width });
  const found: Link[] = [];
  for (const item of items.slice(0, 512)) {
    if (item.subtype !== "Link" || !Array.isArray(item.rect) || item.rect.length !== 4) continue;
    const [x, y] = viewport.convertToViewportPoint(item.rect[0], item.rect[1]);
    const [x2, y2] = viewport.convertToViewportPoint(item.rect[2], item.rect[3]);
    if (![x, y, x2, y2].every(Number.isFinite)) continue;
    const box = {
      left: Math.min(x!, x2!),
      top: Math.min(y!, y2!),
      width: Math.abs(x2! - x!),
      height: Math.abs(y2! - y!),
    };
    const href = validLink(item.url);
    if (href) {
      found.push({ ...box, href });
      continue;
    }
    if (!item.dest) continue;
    const destination = typeof item.dest === "string" ? await pdf.getDestination(item.dest) : item.dest;
    if (!Array.isArray(destination)) continue;
    const ref = destination[0];
    const target = typeof ref === "number" ? ref : await pdf.getPageIndex(ref).catch(() => -1);
    if (Number.isInteger(target) && target >= 0 && target < pdf.numPages) found.push({ ...box, page: target });
  }
  return found;
}

/** Only an inert canvas and selectable text are rendered. A document action never runs.
 * Supported annotations become buttons, with a separate user gesture required for each. */
export function PdfPage({
  pdf,
  session,
  index,
  width,
  ratio,
  query,
  jump,
}: {
  pdf: PDFDocumentProxy;
  session: string;
  index: number;
  width: number;
  ratio: number;
  query: string;
  jump: (index: number) => void;
}) {
  const t = useTranslation();
  const canvas = useRef<HTMLDivElement>(null);
  const text = useRef<HTMLDivElement>(null);
  const [height, setHeight] = useState(width * ratio);
  const [targets, setTargets] = useState<Link[]>([]);
  const [error, setError] = useState("");
  const [painted, setPainted] = useState(0);
  useEffect(() => {
    const host = canvas.current!;
    const container = text.current!;
    let active = true;
    let rendered: PDFPageProxy | undefined;
    let task: RenderTask | undefined;
    let layer: TextLayer | undefined;
    let image: HTMLCanvasElement | undefined;
    setError("");
    setTargets([]);
    const draw = async () => {
      const page = await pdf.getPage(index + 1);
      if (!active) return;
      rendered = page;
      const viewport = page.getViewport({ scale: width / page.getViewport({ scale: 1 }).width });
      const density = canvasScale(viewport.width, viewport.height, window.devicePixelRatio);
      if (viewport.height > 15_000) throw new Error("Page too tall");
      setHeight(viewport.height);
      image = document.createElement("canvas");
      image.width = Math.ceil(viewport.width * density);
      image.height = Math.ceil(viewport.height * density);
      image.setAttribute("aria-label", "Page " + (index + 1));
      image.className = "block h-full w-full";
      task = page.render({
        canvas: image,
        viewport,
        transform: [density, 0, 0, density, 0, 0],
        background: "white",
        annotationMode: AnnotationMode.DISABLE,
      });
      await task.promise;
      if (!active) return;
      host.replaceChildren(image);
      container.style.setProperty("--total-scale-factor", String(viewport.scale));
      layer = new TextLayer({ container, viewport, textContentSource: page.streamTextContent() });
      await layer.render();
      if (active) setPainted((n) => n + 1);
    };
    void draw().catch(() => {
      if (active) setError(t("Could not display page {page}. Open it in another app.", { page: index + 1 }));
    });
    void links(pdf, index, width).then(
      (result) => {
        if (active) setTargets(result);
      },
      () => {
        if (active) setError("Some links on this page could not be read.");
      },
    );
    return () => {
      active = false;
      task?.cancel();
      layer?.cancel();
      // Scrolling can visit thousands of pages. Drop cached images and operators
      // for pages that have left the virtualized viewport.
      rendered?.cleanup();
      host.replaceChildren();
      container.replaceChildren();
      if (image) image.width = image.height = 0;
    };
  }, [pdf, index, width]);

  useEffect(() => {
    const pattern = findPattern(query);
    for (const word of text.current!.querySelectorAll("span")) {
      if (pattern) pattern.lastIndex = 0;
      word.toggleAttribute("data-hit", !!pattern?.test(word.textContent ?? ""));
    }
  }, [painted, query]);

  return (
    <div className="relative overflow-hidden bg-white shadow-sm" style={{ width, height }}>
      <div className="absolute inset-0" ref={canvas} />
      <div className="pdf-text" data-row-text="" ref={text} />
      {targets.map(({ left, top, width: w, height: h, ...target }, i) => (
        <button
          key={i}
          type="button"
          role={"href" in target ? "link" : undefined}
          className="absolute cursor-pointer hover:bg-blue-500/10 focus-visible:outline-2 focus-visible:outline-blue-500"
          style={{ left, top, width: w, height: h }}
          aria-label={"href" in target ? target.href : t("Go to page {page}", { page: target.page + 1 })}
          onClick={() => {
            if ("page" in target) jump(target.page);
            else
              void openLink(session, target.href).catch(() =>
                setError("Could not open this link. Check your browser settings."),
              );
          }}
        />
      ))}
      {error && (
        <p role="alert" className="absolute inset-x-0 top-0 bg-surface p-3 text-sm text-danger">
          {error}
        </p>
      )}
    </div>
  );
}
