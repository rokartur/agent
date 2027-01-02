// The small controls of the appearance page: a slider, a choice, the ring of a chosen card, a color field.
import { motionTokens, prefersReducedMotion } from "@rokartur/ui/motion";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { motion } from "motion/react";
import { useEffect, useId, useMemo, useRef, type CSSProperties } from "react";
import { chipColor } from "./appearance-preview";
import { isThemeColor, resolveAccent } from "./appearance-themes";
import { useTranslation } from "./internationalization";

/** The ring of the chosen card, drawn inside it. The cards of one `group` share it. */
export function Ring({ group }: { group: string }) {
  return (
    <motion.span
      layoutId={group}
      className="appearance-ring"
      aria-hidden="true"
      transition={prefersReducedMotion() ? { duration: 0 } : motionTokens.spring.morph}
    />
  );
}

/**
 * A native range with its value beside it, as T3 Code's settings draw one. Moving it previews at once (`onPreview`);
 * the browser's own `change` event, which a drag fires on release and a key press fires each time, commits
 * (`onCommit`), one undo step each.
 */
export function Slider({
  label,
  value,
  min,
  max,
  step,
  format,
  onPreview,
  onCommit,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step: number;
  format: (value: number) => string;
  onPreview: (value: number) => void;
  onCommit: (value: number) => void;
}) {
  const ref = useRef<HTMLInputElement>(null);
  const commit = useRef(onCommit);
  commit.current = onCommit;
  useEffect(() => {
    const input = ref.current!;
    const listener = () => commit.current(Number(input.value));
    input.addEventListener("change", listener);
    return () => input.removeEventListener("change", listener);
  }, []);
  const ratio = (value - min) / (max - min);
  return (
    <div className="appearance-slider">
      <output className="appearance-value" aria-hidden="true">
        {format(value)}
      </output>
      <input
        ref={ref}
        type="range"
        className="appearance-range"
        aria-label={label}
        aria-valuetext={format(value)}
        min={min}
        max={max}
        step={step}
        value={value}
        // The thumb's center runs 0.5rem short of each end of the track.
        style={{ "--fill": `calc(${ratio * 100}% + ${0.5 - ratio}rem)` } as CSSProperties}
        onChange={(event) => onPreview(Number(event.target.value))}
      />
    </div>
  );
}

export function Choice<T extends string>({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: readonly { value: T; label: string }[];
  value: T;
  onChange: (value: T) => void;
}) {
  return (
    <SegmentedControlRoot
      label={label}
      options={[...options]}
      value={value}
      onValueChange={(next) => onChange(next as T)}
    >
      <SegmentedControlList />
    </SegmentedControlRoot>
  );
}

let pixel: CanvasRenderingContext2D | null | undefined;

/** Any palette value as the `#rrggbb` a color input takes: the browser paints one pixel with it. */
function hexOf(value: string): string {
  if (/^#[0-9a-f]{6}$/i.test(value)) return value;
  pixel ??= document.createElement("canvas").getContext("2d", { willReadFrequently: true });
  if (!pixel) return "#000000";
  const accent = getComputedStyle(document.documentElement).getPropertyValue("--system-accent").trim();
  pixel.clearRect(0, 0, 1, 1);
  // The canvas keeps its last color when it cannot read the new one.
  pixel.fillStyle = "#000000";
  pixel.fillStyle = resolveAccent(value, accent);
  pixel.fillRect(0, 0, 1, 1);
  const [red, green, blue] = pixel.getImageData(0, 0, 1, 1).data;
  return `#${[red!, green!, blue!].map((part) => part.toString(16).padStart(2, "0")).join("")}`;
}

export function ColorField({
  token,
  label,
  value,
  inherited,
  picked,
  onChange,
}: {
  token: string;
  label: string;
  value: string;
  inherited: string;
  picked: boolean;
  onChange: (value: string) => void;
}) {
  const t = useTranslation();
  const id = useId();
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (picked) ref.current?.scrollIntoView({ block: "nearest" });
  }, [picked]);
  const invalid = value !== "" && !isThemeColor(value);
  const hex = useMemo(() => hexOf(value || inherited), [value, inherited]);
  return (
    <div className="appearance-token" data-token={token} data-picked={picked ? "true" : undefined} ref={ref}>
      <span className="appearance-chip" style={{ background: chipColor(value || inherited) }}>
        <input
          type="color"
          aria-label={t("Pick {label} color", { label })}
          value={hex}
          onChange={(event) => onChange(event.target.value)}
        />
      </span>
      <label htmlFor={id}>{label}</label>
      <input
        id={id}
        type="text"
        className="field border"
        value={value}
        placeholder={inherited || t("inherited")}
        aria-invalid={invalid || undefined}
        aria-describedby={invalid ? `${id}-error` : undefined}
        spellCheck={false}
        autoComplete="off"
        onChange={(event) => onChange(event.target.value)}
      />
      {invalid && (
        <span id={`${id}-error`} role="alert" className="sr-only">
          {t("{label}: not a literal color.", { label })}
        </span>
      )}
    </div>
  );
}
