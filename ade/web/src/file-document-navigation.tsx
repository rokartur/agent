import { Button } from "@rokartur/ui/button";
import { Icon } from "./icon";

type IconName = "chevron-left" | "chevron-right" | "plus" | "minus" | "refresh-cw";
export function DocumentButton({
  label,
  icon,
  disabled,
  click,
}: {
  label: string;
  icon: IconName;
  disabled: boolean;
  click: () => void;
}) {
  return (
    <Button
      size="sm"
      className="size-7 min-w-7 shrink-0 rounded-lg p-0"
      variant="ghost"
      type="button"
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={click}
    >
      <Icon name={icon} className="size-3.5" />
    </Button>
  );
}

export function DocumentNavigation({
  name,
  index,
  total,
  titles,
  select,
}: {
  name: "Chapter" | "Page" | "Slide" | "Sheet";
  index: number;
  total: number;
  titles?: string[];
  select: (index: number) => void;
}) {
  return (
    <div className="flex min-h-10 shrink-0 items-center gap-2 border-b border-border/60 px-3 text-xs">
      <DocumentButton
        label={"Previous " + name.toLowerCase()}
        icon="chevron-left"
        disabled={index === 0}
        click={() => select(index - 1)}
      />
      {titles ? (
        <select
          aria-label={name}
          value={index}
          onChange={(event) => select(Number(event.target.value))}
          className="h-7 min-w-0 flex-1 truncate rounded-md border border-border bg-surface px-2"
        >
          {titles.map((title, n) => (
            <option key={n} value={n} dir="auto">
              {title}
            </option>
          ))}
        </select>
      ) : (
        <span aria-live="polite" className="flex-1 text-center tabular-nums">
          {name} {index + 1} of {total}
        </span>
      )}
      <DocumentButton
        label={"Next " + name.toLowerCase()}
        icon="chevron-right"
        disabled={index === total - 1}
        click={() => select(index + 1)}
      />
    </div>
  );
}
