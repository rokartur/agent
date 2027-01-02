import { SelectControl, SelectIcon, SelectPopup, SelectRoot, SelectTrigger, SelectValue } from "@rokartur/ui/select";
import { cn } from "cn";

// The kit reads an empty value as no selection; here it is a choice like the others.
const EMPTY = "choice:empty";
const kept = (value: string) => value || EMPTY;

/** The kit's select, as wide as its value, where the page had a plain `<select>`; `small` is as high as a small button. */
export function ChoiceSelect<T extends string>({
  label,
  value,
  options,
  onChange,
  disabled,
  small,
  className,
  describedBy,
  shown,
}: {
  label: string;
  value: T;
  options: readonly { value: T; label: string; disabled?: boolean }[];
  onChange: (value: T) => void;
  disabled?: boolean;
  small?: boolean;
  className?: string;
  describedBy?: string;
  /** The text on the button, where it is not the chosen option's own. */
  shown?: string;
}) {
  return (
    <SelectRoot
      label={label}
      options={options.map((option) => ({ ...option, value: kept(option.value) }))}
      value={kept(value)}
      onValueChange={(next) => {
        const chosen = options.find((option) => kept(option.value) === next);
        if (chosen) onChange(chosen.value);
      }}
      className="w-auto"
    >
      <SelectControl disabled={disabled}>
        <SelectTrigger
          aria-label={label}
          aria-describedby={describedBy}
          className={cn("w-auto", small && "h-7 min-h-7 gap-1 px-2 text-xs", className)}
        >
          {shown ? (
            <>
              <SelectValue>{shown}</SelectValue>
              <SelectIcon />
            </>
          ) : undefined}
        </SelectTrigger>
        <SelectPopup />
      </SelectControl>
    </SelectRoot>
  );
}
