// A day, a time of day, or both, in the segments of Chromium's `<input type="date">`, `"time"` and `"datetime-local"`,
// with the calendar and the columns of times it opens. WebKit has no picker for a time, WebKitGTK none at all.
import { InputMessage } from "@rokartur/ui/input";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { cn } from "cn";
import { useId, useImperativeHandle, useMemo, useRef, useState, type KeyboardEvent, type Ref } from "react";
import { DateGlyph, DatePicker } from "./date-picker";
import {
  choose,
  COLUMNS,
  datePieces,
  dayValues,
  fieldTag,
  openPicker,
  PART_NAMES,
  partRange,
  partText,
  readValue,
  stepPart,
  timeValues,
  typeDigit,
  typeHalf,
  writeValue,
  type DateKind,
  type Part,
  type Picker,
  type Values,
} from "./date-value";
import { msg, useLocale } from "./internationalization";
import { systemLanguages } from "./locale";

type DateInputProps = {
  kind: DateKind;
  label: string;
  /** "2027-01-02", "09:05" or "2027-01-02T09:05", and "" while a segment is empty or the day does not exist. */
  value: string;
  onChange: (value: string) => void;
  disabled?: boolean;
  invalid?: boolean;
  describedBy?: string;
  /** Hears the keys of the segments first, and has those whose default it prevents. */
  onKeyDown?: (event: KeyboardEvent<HTMLElement>) => void;
  className?: string;
  /** The field; focusing it focuses its first segment. */
  ref?: Ref<HTMLDivElement>;
};

/** The segments and the button of the picker, without a label. `className` dresses it as a field. */
export function DateInput(props: DateInputProps) {
  const { formattingLocale } = useLocale();
  const tag = fieldTag(formattingLocale, systemLanguages());
  // Another language has other segments.
  return <Segments key={`${props.kind} ${tag}`} {...props} tag={tag} />;
}

const PICKER_NAMES: Record<DateKind, string> = {
  date: msg("Show date picker"),
  time: msg("Show time picker"),
  datetime: msg("Show local date and time picker"),
};

function Segments({
  tag,
  kind,
  label,
  value,
  onChange,
  disabled = false,
  invalid = false,
  describedBy,
  onKeyDown,
  className,
  ref,
}: DateInputProps & { tag: string }) {
  const { translate: t } = useLocale();
  const pieces = useMemo(() => datePieces(kind, tag), [kind, tag]);
  const order = pieces.flatMap((piece) => ("part" in piece ? [piece.part] : []));
  const twelve = order.includes("half");
  const [values, setValues] = useState(() => readValue(kind, value, twelve));
  /** The digits typed into the segment since it has the focus. */
  const [typed, setTyped] = useState("");
  const [heard, setHeard] = useState(value);
  if (heard !== value) {
    setHeard(value);
    if (writeValue(kind, values, twelve) !== value) {
      setValues(readValue(kind, value, twelve));
      setTyped("");
    }
  }
  const [open, setOpen] = useState(false);
  /** Stays after it closes, for the panel that fades out. */
  const [picker, setPicker] = useState<Picker | null>(null);
  /** The list of the picker that has the focus first. */
  const [start, setStart] = useState("day");
  const group = useRef<HTMLDivElement>(null);
  const button = useRef<HTMLButtonElement>(null);
  useImperativeHandle(ref, () => group.current!, []);

  const segment = (part: Part) => group.current!.querySelector<HTMLElement>(`[data-part="${part}"]`)!;
  const change = (next: Values) => {
    setValues(next);
    const text = writeValue(kind, next, twelve);
    if (text !== writeValue(kind, values, twelve)) onChange(text);
  };
  const go = (from: Part, by: -1 | 1) => {
    const to = order[order.indexOf(from) + by];
    if (to) segment(to).focus();
  };
  const show = () => {
    const column = COLUMNS.find((part) => order.includes(part) && segment(part) === document.activeElement);
    setStart(kind === "date" ? "day" : (column ?? (kind === "time" ? "hour" : "day")));
    setPicker(openPicker(values, twelve, new Date()));
    setTyped("");
    setOpen(true);
  };
  const pick = (next: Picker, writes: boolean) => {
    setPicker(next);
    if (!writes) return;
    change({
      ...values,
      ...(kind !== "time" && dayValues(next.day)),
      ...(kind !== "date" && timeValues(next.time, twelve)),
    });
  };
  /** Takes back what was picked; false when nothing was. */
  const takeBack = (): boolean => {
    if (!picker || (picker.day === picker.opened.day && picker.time === picker.opened.time)) return false;
    setPicker({ ...choose(picker, picker.opened.day), time: picker.opened.time, scrolled: { hour: 0, minute: 0 } });
    change(picker.before);
    return true;
  };

  const type = (part: Part, letter: string): boolean => {
    if (part === "half") {
      const half = typeHalf(letter, tag);
      if (half !== undefined) change({ ...values, half });
      return half !== undefined;
    }
    if (!/^\d$/.test(letter)) return false;
    const next = typeDigit(part, typed, letter, twelve);
    setTyped(next.typed);
    change({ ...values, [part]: next.value });
    if (next.full) go(part, 1);
    return true;
  };
  const press = (part: Part, event: KeyboardEvent<HTMLElement>): boolean => {
    const { key, altKey, ctrlKey, metaKey, shiftKey } = event;
    if (key === "ArrowDown" && altKey) {
      show();
      return true;
    }
    if (!altKey && !ctrlKey && !metaKey && !shiftKey) {
      switch (key) {
        case " ":
        case "F4":
          show();
          return true;
        case "Enter":
          return submit(event.currentTarget);
        case "ArrowLeft":
        case "ArrowRight":
          go(part, key === "ArrowLeft" ? -1 : 1);
          return true;
        case "ArrowUp":
        case "ArrowDown": {
          const next = stepPart(part, values[part], key === "ArrowUp", twelve, new Date().getFullYear());
          setTyped("");
          change({ ...values, [part]: next });
          return true;
        }
        case "Backspace":
        case "Delete":
          setTyped("");
          change({ ...values, [part]: undefined });
          return true;
      }
    }
    return !altKey && !ctrlKey && !metaKey && key.length === 1 && type(part, key);
  };

  return (
    <div
      ref={group}
      role="group"
      aria-label={label}
      aria-describedby={describedBy}
      aria-disabled={disabled || undefined}
      aria-invalid={invalid || undefined}
      data-value={value}
      tabIndex={disabled ? undefined : -1}
      className={cn("date-input", className)}
      onFocus={(event) => {
        // A press beside the segments, or on the label, goes to the first one.
        if (event.target === event.currentTarget) segment(order[0]!).focus();
      }}
    >
      <div className="date-parts">
        {pieces.map((piece, at) => {
          if ("between" in piece) return <span key={at}>{piece.between}</span>;
          const { part } = piece;
          const [least, most] = partRange(part, twelve);
          return (
            <span
              key={part}
              role="spinbutton"
              aria-label={t(PART_NAMES[part])}
              aria-valuenow={values[part]}
              aria-valuetext={partText(part, values[part], tag)}
              aria-valuemin={least}
              aria-valuemax={most}
              aria-disabled={disabled || undefined}
              data-part={part}
              tabIndex={disabled ? undefined : 0}
              onFocus={() => setTyped("")}
              onMouseDown={() => setTyped("")}
              onKeyDown={(event) => {
                onKeyDown?.(event);
                if (event.defaultPrevented || !press(part, event)) return;
                event.preventDefault();
                event.stopPropagation();
              }}
            >
              {partText(part, values[part], tag)}
            </span>
          );
        })}
      </div>
      {!disabled && (
        <Popover
          open={open}
          onOpenChange={(next, details) => {
            if (next) show();
            else if (details.reason === "escape-key" && takeBack()) details.cancel();
            else setOpen(false);
          }}
        >
          <PopoverTrigger
            ref={button}
            aria-label={t(PICKER_NAMES[kind])}
            className="date-indicator"
            data-kind={kind}
            // The focus stays in the segment, whose column the picker begins at.
            onMouseDown={(event) => event.preventDefault()}
          >
            <DateGlyph name={kind === "time" ? "clock" : "calendar"} />
          </PopoverTrigger>
          <PopoverContent
            anchor={group.current}
            sideOffset={0}
            initialFocus={`[data-list="${start}"]`}
            finalFocus={() => button.current}
            aria-label={t(PICKER_NAMES[kind])}
            className="max-w-none min-w-0 p-0"
          >
            {picker && (
              <DatePicker
                kind={kind}
                tag={tag}
                twelve={twelve}
                picker={picker}
                onPick={pick}
                onScroll={(scroll) => setPicker((old) => old && scroll(old))}
                onClear={() => change({})}
                onClose={() => setOpen(false)}
              />
            )}
          </PopoverContent>
        </Popover>
      )}
    </div>
  );
}

/** Enter submits the form as from an `<input>`: through its button, unless that is off. False without a form. */
function submit(from: HTMLElement): boolean {
  const form = from.closest("form");
  if (!form) return false;
  [...form.querySelectorAll("button")].find((button) => button.type === "submit")?.click();
  return true;
}

type DateFieldProps = Omit<DateInputProps, "invalid"> & {
  /** Keeps the label for assistive tech only. */
  hideLabel?: boolean;
  description?: string;
  error?: string;
};

/** The kit's `Input` for a date or a time: a label, the field, a description and an error under it. */
export function DateField({ hideLabel, description, error, describedBy, className, ...props }: DateFieldProps) {
  const id = useId();
  const hintId = description ? `${id}description` : undefined;
  const errorId = error ? `${id}error` : undefined;
  return (
    <div className="grid min-w-0">
      {!hideLabel && (
        // A <label> gives a press on it to no group. Tab reaches the field without it.
        // oxlint-disable-next-line jsx-a11y/click-events-have-key-events, jsx-a11y/no-static-element-interactions
        <div
          className="mb-1.5 text-sm font-medium text-foreground"
          onClick={(event) => event.currentTarget.parentElement!.querySelector<HTMLElement>(".date-input")!.focus()}
        >
          {props.label}
        </div>
      )}
      <DateInput
        {...props}
        invalid={!!error}
        describedBy={[describedBy, hintId, errorId].filter(Boolean).join(" ") || undefined}
        className={cn(
          "date-box min-h-control-md w-full rounded-control border bg-control-surface px-[calc(0.75rem-1px)] text-sm text-foreground",
          className,
        )}
      />
      <InputMessage id={hintId} text={description} className="text-muted" />
      <InputMessage id={errorId} text={error} className="text-danger" alert />
    </div>
  );
}
