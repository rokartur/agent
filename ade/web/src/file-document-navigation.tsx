import { Button } from "@rokartur/ui/button";
import type { IconName } from "../icons";
import { ChoiceSelect } from "./choice-select";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";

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
      size="icon-xs"
      className="shrink-0"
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

const STEPS = {
  Chapter: { name: msg("Chapter"), previous: msg("Previous chapter"), next: msg("Next chapter") },
  Page: { name: msg("Page"), previous: msg("Previous page"), next: msg("Next page") },
  Slide: { name: msg("Slide"), previous: msg("Previous slide"), next: msg("Next slide") },
  Sheet: { name: msg("Sheet"), previous: msg("Previous sheet"), next: msg("Next sheet") },
};

export function DocumentNavigation({
  name,
  index,
  total,
  titles,
  select,
}: {
  name: keyof typeof STEPS;
  index: number;
  total: number;
  titles?: string[];
  select: (index: number) => void;
}) {
  const t = useTranslation();
  return (
    <div className="flex min-h-10 shrink-0 items-center gap-2 border-b border-border-subtle px-3 text-xs">
      <DocumentButton
        label={t(STEPS[name].previous)}
        icon="chevron-left"
        disabled={index === 0}
        click={() => select(index - 1)}
      />
      {titles ? (
        <ChoiceSelect
          small
          label={t(STEPS[name].name)}
          value={String(index)}
          options={titles.map((title, n) => ({ value: String(n), label: title }))}
          onChange={(n) => select(Number(n))}
          className="min-h-control-xs min-w-0 rounded-md px-2 text-xs"
        />
      ) : (
        <span aria-live="polite" className="flex-1 text-center tabular-nums">
          {t("{name} {number} of {total}", { name: t(STEPS[name].name), number: index + 1, total })}
        </span>
      )}
      <DocumentButton
        label={t(STEPS[name].next)}
        icon="chevron-right"
        disabled={index === total - 1}
        click={() => select(index + 1)}
      />
    </div>
  );
}
