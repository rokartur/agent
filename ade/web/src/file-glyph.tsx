import { cn } from "cn";
import { icons } from "virtual:icons";
import { fileMark, type FileMark } from "./file-kind";

/** A file's mark in the color of its type; a generic page for a file of no known type. */
export function FileGlyph({ name }: { name: string }) {
  if (name.toLowerCase().endsWith(".svg")) return <SvgMark />;
  const mark = fileMark(name);
  if (mark && "label" in mark) return <Letters mark={mark} />;
  return (
    <span
      aria-hidden
      className="inline-block size-3.5 shrink-0 bg-current text-secondary"
      style={{ maskImage: `url("${icons[mark?.icon ?? "file-text"]}")`, maskSize: "100% 100%", color: mark?.color }}
    />
  );
}

function Letters({ mark: { label, plate, color } }: { mark: Extract<FileMark, { label: string }> }) {
  return (
    <span
      aria-hidden
      className={cn(
        "grid size-3.5 shrink-0 place-items-center leading-none font-bold whitespace-nowrap",
        plate && "rounded-[4px] bg-clip-content p-px",
      )}
      style={{
        color,
        backgroundColor: plate ? "color-mix(in srgb, currentColor 20%, transparent)" : undefined,
        fontSize: plate ? (PLATE_SIZES[label.length] ?? 7) : 9,
      }}
    >
      {label}
    </span>
  );
}

/** Pixels by the number of letters that have to fit a plate of 12. */
const PLATE_SIZES: Record<number, number> = { 1: 10, 3: 5.5 };

function SvgMark() {
  return (
    <span
      aria-hidden
      className="relative inline-block size-3.5 shrink-0"
      style={{ color: "light-dark(#d47628, #ffa359)" }}
    >
      <span className="absolute left-0 top-0 size-2.5 rounded-full bg-current opacity-50" />
      <span className="absolute bottom-0 right-0 size-2.5 rounded-[2px] bg-current outline outline-[var(--background)]" />
    </span>
  );
}
