import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useEffect, useRef, useState } from "react";

type Tool = "rect" | "arrow";
type Shape = { tool: Tool; x1: number; y1: number; x2: number; y2: number };

/** Modal canvas editor for drawing rectangles and arrows onto an image before attaching it to a prompt. */
export function AnnotateDialog({
  file,
  onClose,
  onDone,
}: {
  file: File | null;
  onClose: () => void;
  onDone: (annotated: File) => void;
}) {
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const imageRef = useRef<HTMLImageElement | null>(null);
  const [tool, setTool] = useState<Tool>("rect");
  const [shapes, setShapes] = useState<Shape[]>([]);
  const [draft, setDraft] = useState<Shape | null>(null);

  useEffect(() => {
    if (!file) return;
    setShapes([]);
    setDraft(null);
    const url = URL.createObjectURL(file);
    const image = new Image();
    image.onload = () => {
      imageRef.current = image;
      const canvas = canvasRef.current;
      if (!canvas) return;
      canvas.width = image.naturalWidth;
      canvas.height = image.naturalHeight;
      drawCanvas(canvas, image, [], null);
    };
    image.src = url;
    return () => {
      imageRef.current = null;
      URL.revokeObjectURL(url);
    };
  }, [file]);

  useEffect(() => {
    const canvas = canvasRef.current;
    const image = imageRef.current;
    if (canvas && image) drawCanvas(canvas, image, shapes, draft);
  }, [shapes, draft]);

  const point = (event: React.PointerEvent<HTMLCanvasElement>) => {
    const canvas = canvasRef.current!;
    const rect = canvas.getBoundingClientRect();
    return {
      x: ((event.clientX - rect.left) / rect.width) * canvas.width,
      y: ((event.clientY - rect.top) / rect.height) * canvas.height,
    };
  };

  const save = () => {
    const canvas = canvasRef.current;
    if (!canvas || !file) return;
    canvas.toBlob((blob) => {
      if (!blob) return;
      const stem = file.name.replace(/\.[^.]+$/, "");
      onDone(new File([blob], `${stem}-annotated.png`, { type: "image/png" }));
    }, "image/png");
  };

  return (
    <Dialog open={file !== null} onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="max-w-4xl">
        <DialogHeader title="Annotate image" description="Draw rectangles or arrows before attaching." />
        <DialogBody className="flex flex-col gap-3">
          <div className="flex items-center gap-2">
            <Button size="sm" variant={tool === "rect" ? "primary" : "secondary"} onClick={() => setTool("rect")}>
              Rectangle
            </Button>
            <Button size="sm" variant={tool === "arrow" ? "primary" : "secondary"} onClick={() => setTool("arrow")}>
              Arrow
            </Button>
            <Button
              size="sm"
              variant="ghost"
              disabled={shapes.length === 0}
              onClick={() => setShapes((prev) => prev.slice(0, -1))}
            >
              Undo
            </Button>
            <span className="flex-1" />
            <Button size="sm" variant="ghost" onClick={onClose}>
              Cancel
            </Button>
            <Button size="sm" variant="primary" onClick={save}>
              Done
            </Button>
          </div>
          <div className="flex max-h-[65vh] items-center justify-center overflow-auto rounded border border-border bg-surface-muted p-2">
            <canvas
              ref={canvasRef}
              aria-label="Annotation canvas"
              className="max-h-[60vh] max-w-full cursor-crosshair object-contain"
              onPointerDown={(event) => {
                event.currentTarget.setPointerCapture(event.pointerId);
                const { x, y } = point(event);
                setDraft({ tool, x1: x, y1: y, x2: x, y2: y });
              }}
              onPointerMove={(event) => {
                if (!draft) return;
                const { x, y } = point(event);
                setDraft({ ...draft, x2: x, y2: y });
              }}
              onPointerUp={() => {
                if (!draft) return;
                setShapes((prev) => [...prev, draft]);
                setDraft(null);
              }}
            />
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function drawCanvas(canvas: HTMLCanvasElement, image: HTMLImageElement, shapes: Shape[], draft: Shape | null) {
  const ctx = canvas.getContext("2d");
  if (!ctx) return;
  ctx.clearRect(0, 0, canvas.width, canvas.height);
  ctx.drawImage(image, 0, 0);
  const strokeWidth = Math.max(3, Math.round(Math.max(canvas.width, canvas.height) / 240));
  ctx.strokeStyle = "#ef4444";
  ctx.fillStyle = "#ef4444";
  ctx.lineWidth = strokeWidth;
  ctx.lineCap = "round";
  ctx.lineJoin = "round";
  for (const shape of draft ? [...shapes, draft] : shapes) {
    if (shape.tool === "rect") {
      ctx.strokeRect(shape.x1, shape.y1, shape.x2 - shape.x1, shape.y2 - shape.y1);
    } else {
      ctx.beginPath();
      ctx.moveTo(shape.x1, shape.y1);
      ctx.lineTo(shape.x2, shape.y2);
      ctx.stroke();
      const angle = Math.atan2(shape.y2 - shape.y1, shape.x2 - shape.x1);
      const head = strokeWidth * 4;
      ctx.beginPath();
      ctx.moveTo(shape.x2, shape.y2);
      ctx.lineTo(shape.x2 - head * Math.cos(angle - Math.PI / 6), shape.y2 - head * Math.sin(angle - Math.PI / 6));
      ctx.lineTo(shape.x2 - head * Math.cos(angle + Math.PI / 6), shape.y2 - head * Math.sin(angle + Math.PI / 6));
      ctx.closePath();
      ctx.fill();
    }
  }
}
