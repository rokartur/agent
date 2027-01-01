// The small controls of the appearance page: a row, a range, a choice, a switch, a font field, a color field.
import { Input } from "@rokartur/ui/input";
import { motionTokens, prefersReducedMotion } from "@rokartur/ui/motion";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { SelectControl, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { motion } from "motion/react";
import { useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import { sanitizeFontFamilies } from "./appearance-model";
import { isThemeColor, resolveAccent } from "./appearance-themes";
import { useTranslation } from "./internationalization";

export function Section({ title, children, id }: { title: string; children: ReactNode; id?: string }) {
  const heading = useId();
  return (
    <section aria-labelledby={heading} className="appearance-section" id={id}>
      <h2 id={heading}>{title}</h2>
      <div className="appearance-card">{children}</div>
    </section>
  );
}

export function Row({
  title,
  description,
  children,
  stack,
  labelId,
  id,
}: {
  title: string;
  description?: ReactNode;
  children: ReactNode;
  stack?: boolean;
  labelId?: string;
  /** The name a link or a settings search result finds the row by. */
  id?: string;
}) {
  return (
    <div className="appearance-row" id={id} data-stack={stack ? "true" : undefined}>
      <div className="appearance-row-text">
        <span id={labelId}>{title}</span>
        {description && <span>{description}</span>}
      </div>
      <div className="appearance-control">{children}</div>
    </div>
  );
}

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

/** The rows few people change, folded at the end of a section until they are asked for. */
export function Fold({
  open,
  onOpen,
  children,
}: {
  open: boolean;
  onOpen: (open: boolean) => void;
  children: ReactNode;
}) {
  const t = useTranslation();
  return (
    <details
      className="appearance-row"
      data-stack="true"
      open={open}
      onToggle={(event) => onOpen(event.currentTarget.open)}
    >
      <summary className="cursor-pointer text-sm font-medium">{t("Advanced")}</summary>
      <div className="mt-3 flex flex-col gap-3">{children}</div>
    </details>
  );
}

/**
 * A native range drawn with the kit's tokens. Moving it previews at once (`onPreview`); the browser's own `change`
 * event, which a drag fires on release and a key press fires each time, commits (`onCommit`), one undo step each.
 */
export function Range({
  label,
  value,
  min,
  max,
  step = 1,
  format = (n) => String(n),
  onPreview,
  onCommit,
  disabled,
}: {
  label: string;
  value: number;
  min: number;
  max: number;
  step?: number;
  format?: (value: number) => string;
  onPreview: (value: number) => void;
  onCommit: (value: number) => void;
  disabled?: boolean;
}) {
  const ref = useRef<HTMLInputElement>(null);
  const commit = useRef(onCommit);
  commit.current = onCommit;
  useEffect(() => {
    const input = ref.current;
    if (!input) return;
    const listener = () => commit.current(Number(input.value));
    input.addEventListener("change", listener);
    return () => input.removeEventListener("change", listener);
  }, []);
  return (
    <>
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
        disabled={disabled}
        style={{ "--fill": `${((value - min) / (max - min)) * 100}%` } as React.CSSProperties}
        onChange={(event) => onPreview(Number(event.target.value))}
      />
      <output className="appearance-value" aria-hidden="true">
        {format(value)}
      </output>
    </>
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

export function Select({
  label,
  options,
  value,
  onChange,
}: {
  label: string;
  options: readonly { value: string; label: string }[];
  value: string;
  onChange: (value: string) => void;
}) {
  return (
    <SelectRoot label={label} options={[...options]} value={value} onValueChange={onChange} className="w-48">
      <SelectControl aria-label={label}>
        <SelectTrigger aria-label={`${label}: ${options.find((option) => option.value === value)?.label ?? value}`} />
        <SelectPopup />
      </SelectControl>
    </SelectRoot>
  );
}

export function Toggle({
  label,
  checked,
  onChange,
}: {
  label: string;
  checked: boolean;
  onChange: (checked: boolean) => void;
}) {
  return <Switch aria-label={label} checked={checked} onCheckedChange={onChange} />;
}

// ---- fonts ------------------------------------------------------------------------------------------------

let probe: CanvasRenderingContext2D | null | undefined;
const width = (font: string, text: string) => {
  probe ??= document.createElement("canvas").getContext("2d");
  if (!probe) return null;
  probe.font = `72px ${font}`;
  return probe.measureText(text).width;
};

/** Whether this device has `family`: it measures differently from each generic family it would otherwise fall back to. */
export function isFontInstalled(family: string): boolean {
  const name = family.replace(/^["']|["']$/g, "");
  if (/^(serif|sans-serif|monospace|system-ui|ui-monospace|cursive|fantasy)$/i.test(name)) return true;
  const text = "mmmmmmmmmmlli1O0@#Rag fjord";
  return ["monospace", "serif", "sans-serif"].some((generic) => {
    const base = width(generic, text);
    const own = width(`"${name}", ${generic}`, text);
    return base !== null && own !== null && own !== base;
  });
}

const unquoted = (list: string) =>
  list
    .split(",")
    .map((name) => name.trim().replace(/^"(.*)"$/, "$1"))
    .filter(Boolean)
    .join(", ");

export function FontField({
  label,
  value,
  placeholder,
  suggestions,
  onPreview,
  onCommit,
  onCancel,
}: {
  label: string;
  /** The stored list, which `sanitizeFontFamilies` wrote. */
  value: string;
  placeholder: string;
  suggestions: readonly string[];
  onPreview: (text: string) => void;
  onCommit: (text: string) => void;
  /** Escape: the preview is dropped, and what was committed shows again. */
  onCancel: () => void;
}) {
  const id = useId();
  const [draft, setDraft] = useState(unquoted(value));
  const [typing, setTyping] = useState(false);
  // Escape leaves the field by blurring it; that blur must not commit what was typed.
  const cancelled = useRef(false);
  // `value` is what is shown, preview included; Escape goes back to what it was when the field was entered.
  const entered = useRef(value);
  useEffect(() => {
    if (!typing) setDraft(unquoted(value));
  }, [value, typing]);
  const installed = useMemo(() => suggestions.filter(isFontInstalled), [suggestions]);
  const names = sanitizeFontFamilies(draft).split(", ").filter(Boolean);
  const missing = names.filter((name) => !isFontInstalled(name));
  const note =
    draft.trim() === ""
      ? "Using the default."
      : names.length === 0
        ? "Not a font name: use plain names separated by commas."
        : missing.length
          ? `Not found on this device: ${missing.map((name) => name.replace(/"/g, "")).join(", ")}. The next font in the list is used.`
          : "Installed.";
  return (
    <div className="min-w-0 flex-1">
      <Input
        label={label}
        value={draft}
        placeholder={placeholder}
        list={`${id}-fonts`}
        description={note}
        autoComplete="off"
        spellCheck={false}
        onFocus={() => {
          entered.current = value;
          setTyping(true);
        }}
        onChange={(event) => {
          setDraft(event.target.value);
          onPreview(event.target.value);
        }}
        onBlur={() => {
          setTyping(false);
          if (cancelled.current) cancelled.current = false;
          else onCommit(draft);
        }}
        onKeyDown={(event) => {
          if (event.key === "Enter") event.currentTarget.blur();
          else if (event.key === "Escape") {
            event.stopPropagation();
            cancelled.current = true;
            setDraft(unquoted(entered.current));
            onCancel();
            event.currentTarget.blur();
          }
        }}
      />
      <datalist id={`${id}-fonts`}>
        {installed.map((name) => (
          <option key={name} value={name} />
        ))}
      </datalist>
    </div>
  );
}

// ---- colors -----------------------------------------------------------------------------------------------

/** What to paint a chip with for a palette value, which may be `ACCENT[aa]`. */
export function chipColor(value: string): string {
  const accent = /^ACCENT([0-9a-f]{2})?$/.exec(value);
  if (accent) {
    return accent[1]
      ? `color-mix(in srgb, var(--system-accent) ${Math.round((parseInt(accent[1], 16) / 255) * 100)}%, transparent)`
      : "var(--system-accent)";
  }
  return isThemeColor(value) ? value : "transparent";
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
          aria-label={`Pick ${label} color`}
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
        placeholder={inherited || "inherited"}
        aria-invalid={invalid || undefined}
        aria-describedby={invalid ? `${id}-error` : undefined}
        spellCheck={false}
        autoComplete="off"
        onChange={(event) => onChange(event.target.value)}
      />
      {invalid && (
        <span id={`${id}-error`} role="alert" className="sr-only">
          {label}: not a literal color.
        </span>
      )}
    </div>
  );
}
