// Drawing on an image attachment before it is sent: freehand, arrows, text labels and an eraser over the picture, then
// a copy with the marks painted in. The geometry and the paint calls are in annotate.ts; this is the dialog around
// them. The picture is decoded straight from the file (no URL), so it works under the app's content security policy.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { cn } from "cn";
import {
  useCallback,
  useEffect,
  useRef,
  useState,
  type KeyboardEvent as ReactKeyboardEvent,
  type PointerEvent as ReactPointerEvent,
} from "react";
import {
  ANNOTATION_COLORS,
  LABEL_CSS_PX,
  STROKE_CSS_PX,
  TOOLS,
  addStrokePoint,
  annotatedFile,
  arrowHead,
  clampPoint,
  commit,
  drawShapes,
  eraseAt,
  labelFont,
  newHistory,
  scaleFor,
  toolForKey,
  undo,
  type Point,
  type Shape,
  type Tool,
} from "./annotate";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { titledKey } from "./key-title";

const COLOR_NAMES = ["Accent", "Red", "Amber", "Green", "White", "Black"];
const TOOL_ICONS = {
  rectangle: () => <Icon name="square" className="size-4" />,
  draw: () => <Icon name="pencil" className="size-4" />,
  arrow: () => <Icon name="arrow-up-right" className="size-4" />,
  text: () => <Icon name="a-large-small" className="size-4" />,
  erase: () => <Icon name="eraser" className="size-4" />,
};
const toolButton =
  "inline-flex size-8 items-center justify-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground aria-pressed:bg-surface-muted aria-pressed:text-foreground disabled:opacity-40";

/** The tools, colours and the buttons that end the drawing. */
export function AnnotateToolbar({
  tool,
  color,
  canUndo,
  ready,
  saving,
  onTool,
  onColor,
  onUndo,
  onCancel,
  onDone,
}: {
  tool: Tool;
  color: string;
  canUndo: boolean;
  /** The picture is decoded and can be drawn on. */
  ready: boolean;
  saving: boolean;
  onTool: (tool: Tool) => void;
  onColor: (color: string) => void;
  onUndo: () => void;
  onCancel: () => void;
  onDone: () => void;
}) {
  const t = useTranslation();
  return (
    <div className="flex flex-wrap items-center gap-3">
      <div role="group" aria-label={t("Drawing tool")} className="flex gap-1">
        {TOOLS.map((entry) => {
          const Glyph = TOOL_ICONS[entry.tool];
          return (
            <button
              key={entry.tool}
              type="button"
              aria-label={entry.label}
              title={`${entry.label} (${entry.key})`}
              aria-pressed={tool === entry.tool}
              disabled={!ready}
              onClick={() => onTool(entry.tool)}
              className={toolButton}
            >
              <Glyph />
            </button>
          );
        })}
      </div>
      <div role="group" aria-label={t("Stroke color")} className="flex items-center gap-1.5">
        {ANNOTATION_COLORS.map((value, ix) => (
          <button
            key={value}
            type="button"
            aria-label={COLOR_NAMES[ix]}
            title={COLOR_NAMES[ix]}
            aria-pressed={color === value}
            disabled={!ready}
            onClick={() => onColor(value)}
            className="size-5 rounded-full border border-black/20 outline-offset-2 aria-pressed:outline-2 aria-pressed:outline-[var(--system-accent)] disabled:opacity-40"
            style={{ background: value }}
          />
        ))}
      </div>
      <button
        type="button"
        aria-label={t("Undo")}
        title={titledKey(t("Undo"), "mod+z")}
        disabled={!canUndo}
        onClick={onUndo}
        className={toolButton}
      >
        <Icon name="undo-2" className="size-4" />
      </button>
      <span className="flex-1" />
      <Button variant="ghost" disabled={saving} onClick={onCancel}>
        {t("Cancel")}
      </Button>
      <Button variant="primary" disabled={!ready} loading={saving} onClick={onDone}>
        {t("Done")}
      </Button>
    </div>
  );
}

type Label = { at: Point; left: number; top: number; text: string };

type Props = {
  /** The picture to draw on. */
  file: File;
  /** Takes the marked copy; the original is untouched. */
  onDone: (file: File) => void;
  onCancel: () => void;
};

export function AnnotateDialog({ file, onDone, onCancel }: Props) {
  const t = useTranslation();
  const [bitmap, setBitmap] = useState<ImageBitmap | null>(null);
  const [failed, setFailed] = useState("");
  const [history, setHistory] = useState(newHistory);
  const [tool, setTool] = useState<Tool>("draw");
  const [color, setColor] = useState(ANNOTATION_COLORS[1]);
  /** The stroke or arrow under the pointer, before it joins the history. */
  const [draft, setDraft] = useState<Shape | null>(null);
  /** The same shape as the pointer's handlers read it: several moves can arrive between two renders, and each one
   * builds on the move before it, not on the last shape that was painted. */
  const drawn = useRef<Shape | null>(null);
  const [label, setLabel] = useState<Label | null>(null);
  const [saving, setSaving] = useState(false);
  const [error, setError] = useState("");
  const stage = useRef<HTMLDivElement>(null);
  const base = useRef<HTMLCanvasElement>(null);
  const ink = useRef<HTMLCanvasElement>(null);
  const erasing = useRef(false);
  /** Enter and Escape end a label themselves; the blur that follows must not end it again. */
  const labelEnded = useRef(false);
  const sketch = (shape: Shape | null) => {
    drawn.current = shape;
    setDraft(shape);
  };

  useEffect(() => {
    let live = true;
    createImageBitmap(file).then(
      (decoded) => {
        if (live) setBitmap(decoded);
        else decoded.close();
      },
      () => {
        if (live) setFailed(t("This image cannot be opened for drawing."));
      },
    );
    return () => {
      live = false;
    };
  }, [file, t]);
  useEffect(() => () => bitmap?.close(), [bitmap]);

  /** A CSS variable as the colour it has here: a canvas takes no variables. */
  const resolve = useCallback((value: string) => {
    if (!value.startsWith("var(") || !stage.current) return value;
    return getComputedStyle(stage.current).getPropertyValue(value.slice(4, -1)).trim() || "#0a84ff";
  }, []);

  useEffect(() => {
    const canvas = base.current;
    if (!bitmap || !canvas) return;
    canvas.width = bitmap.width;
    canvas.height = bitmap.height;
    canvas.getContext("2d")?.drawImage(bitmap, 0, 0);
  }, [bitmap]);

  useEffect(() => {
    const canvas = ink.current;
    const context = canvas?.getContext("2d");
    if (!bitmap || !canvas || !context) return;
    if (canvas.width !== bitmap.width || canvas.height !== bitmap.height) {
      canvas.width = bitmap.width;
      canvas.height = bitmap.height;
    }
    context.clearRect(0, 0, canvas.width, canvas.height);
    drawShapes(context, draft ? [...history.shapes, draft] : history.shapes, resolve);
  }, [bitmap, history, draft, resolve]);

  /** Picture pixels per CSS pixel, at the size the picture is shown now. */
  const zoom = () => {
    const shown = ink.current?.getBoundingClientRect();
    return bitmap && shown ? scaleFor(bitmap, shown) : 1;
  };
  const toPicture = (event: { clientX: number; clientY: number }): Point | null => {
    const shown = ink.current?.getBoundingClientRect();
    if (!bitmap || !shown?.width || !shown.height) return null;
    return {
      x: ((event.clientX - shown.left) * bitmap.width) / shown.width,
      y: ((event.clientY - shown.top) * bitmap.height) / shown.height,
    };
  };
  const measure = (text: string, size: number) => {
    const context = ink.current?.getContext("2d");
    if (!context) return text.length * size * 0.6;
    context.font = labelFont(size);
    return context.measureText(text).width;
  };
  const erase = (point: Point) => {
    const reach = 6 * zoom();
    setHistory((current) => {
      const next = eraseAt(current.shapes, point, reach, measure);
      return next ? commit(current, next) : current;
    });
  };
  const endLabel = (keep: boolean) => {
    if (!label) return;
    const text = label.text.trim();
    if (keep && text) {
      const size = LABEL_CSS_PX * zoom();
      setHistory((current) => commit(current, [...current.shapes, { kind: "text", color, size, at: label.at, text }]));
    }
    setLabel(null);
  };

  const onPointerDown = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    const point = toPicture(event);
    if (!bitmap || !point || event.button !== 0) return;
    event.currentTarget.setPointerCapture(event.pointerId);
    const at = clampPoint(point, bitmap);
    const width = STROKE_CSS_PX * zoom();
    if (tool === "draw") sketch({ kind: "stroke", color, width, points: [at] });
    else if (tool === "arrow" || tool === "rectangle") sketch({ kind: tool, color, width, from: at, to: at });
    else if (tool === "erase") {
      erasing.current = true;
      erase(point);
    } else {
      // A click elsewhere keeps the label that was being typed and starts the next one.
      endLabel(true);
      const frame = stage.current?.getBoundingClientRect();
      labelEnded.current = false;
      setLabel({ at, left: event.clientX - (frame?.left ?? 0), top: event.clientY - (frame?.top ?? 0), text: "" });
      event.preventDefault();
    }
  };
  const onPointerMove = (event: ReactPointerEvent<HTMLCanvasElement>) => {
    const point = toPicture(event);
    if (!bitmap || !point) return;
    if (erasing.current) return erase(point);
    const shape = drawn.current;
    if (shape?.kind === "stroke") {
      const points = addStrokePoint(shape.points, point, bitmap, 1.5 * zoom());
      if (points !== shape.points) sketch({ ...shape, points });
    } else if (shape?.kind === "arrow" || shape?.kind === "rectangle") {
      sketch({ ...shape, to: clampPoint(point, bitmap) });
    }
  };
  const onPointerUp = () => {
    erasing.current = false;
    const shape = drawn.current;
    if (!shape) return;
    // An arrow too short to have a head was a click, not an arrow.
    const keep =
      shape.kind === "rectangle"
        ? Math.min(Math.abs(shape.from.x - shape.to.x), Math.abs(shape.from.y - shape.to.y)) >= shape.width
        : shape.kind !== "arrow" || arrowHead(shape.from, shape.to, shape.width) !== null;
    if (keep) setHistory((current) => commit(current, [...current.shapes, shape]));
    sketch(null);
  };

  const done = async () => {
    if (!bitmap || saving) return;
    if (!history.shapes.length) return onCancel();
    setSaving(true);
    setError("");
    try {
      const canvas = document.createElement("canvas");
      canvas.width = bitmap.width;
      canvas.height = bitmap.height;
      const context = canvas.getContext("2d");
      if (!context) throw new Error("no canvas");
      context.drawImage(bitmap, 0, 0);
      drawShapes(context, history.shapes, resolve);
      const blob = await new Promise<Blob | null>((taken) => canvas.toBlob(taken, "image/png"));
      onDone(await annotatedFile(file.name, blob));
    } catch {
      setError(t("The drawing could not be saved. Try again or cancel."));
    } finally {
      setSaving(false);
    }
  };

  const onKeyDown = (event: ReactKeyboardEvent<HTMLDivElement>) => {
    // Without a picture the tools are disabled, and their keys with them.
    if (!bitmap || label || saving) return;
    if ((event.metaKey || event.ctrlKey) && !event.shiftKey && event.key.toLowerCase() === "z") {
      event.preventDefault();
      return setHistory(undo);
    }
    if (event.metaKey || event.ctrlKey || event.altKey) return;
    // Enter on a button presses that button; anywhere else it is Done.
    if (event.key === "Enter" && !(event.target instanceof HTMLButtonElement)) {
      event.preventDefault();
      return void done();
    }
    const next = toolForKey(event.key);
    if (next) {
      event.preventDefault();
      setTool(next);
    }
  };

  return (
    <Dialog
      open
      onOpenChange={(next) => {
        if (next || saving) return;
        // Escape while a label is typed drops the label, not the drawing.
        if (label) return setLabel(null);
        onCancel();
      }}
    >
      {/* The keys are the dialog's own: they work wherever its focus is, also right after it opens and after a stroke
          on the picture, which is not focusable. The dialog takes the focus itself, so Enter is Done and not the
          close button of its header. */}
      <DialogPopup className="w-auto max-w-[min(96vw,72rem)]" initialFocus="content" onKeyDown={onKeyDown}>
        <DialogHeader
          title={t("Draw on {name}", { name: file.name })}
          description={t("Mark the picture, then choose Done to attach the marked copy.")}
        />
        <DialogBody>
          <div className="flex flex-col gap-3">
            <AnnotateToolbar
              tool={tool}
              color={color}
              canUndo={history.past.length > 0}
              ready={bitmap !== null}
              saving={saving}
              onTool={setTool}
              onColor={setColor}
              onUndo={() => setHistory(undo)}
              onCancel={onCancel}
              onDone={() => void done()}
            />
            {error && <p role="alert">{error}</p>}
            {failed && <p role="alert">{failed}</p>}
            {!failed && !bitmap && <p role="status">{t("Opening the picture…")}</p>}
            {bitmap && (
              <div ref={stage} className="relative self-center">
                <canvas ref={base} className="block max-h-[70vh] max-w-full rounded-md" />
                <canvas
                  ref={ink}
                  role="img"
                  aria-label={t("Drawing on {name}", { name: file.name })}
                  className={cn(
                    "absolute inset-0 size-full touch-none",
                    tool === "text" ? "cursor-text" : "cursor-crosshair",
                  )}
                  onPointerDown={onPointerDown}
                  onPointerMove={onPointerMove}
                  onPointerUp={onPointerUp}
                  onPointerCancel={onPointerUp}
                />
                {label && (
                  <input
                    aria-label={t("Text label")}
                    autoFocus
                    value={label.text}
                    onChange={(event) => setLabel({ ...label, text: event.target.value })}
                    onKeyDown={(event) => {
                      // The dialog's own keys (tools, Done, undo) are letters and Enter: here they are text.
                      event.stopPropagation();
                      if (event.key !== "Enter" && event.key !== "Escape") return;
                      event.preventDefault();
                      labelEnded.current = true;
                      endLabel(event.key === "Enter");
                    }}
                    onBlur={() => {
                      if (!labelEnded.current) endLabel(true);
                    }}
                    className="absolute min-w-24 rounded border border-white/60 bg-black/40 px-1 font-semibold outline-none"
                    style={{ left: label.left, top: label.top, fontSize: LABEL_CSS_PX, color: resolve(color) }}
                  />
                )}
              </div>
            )}
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
