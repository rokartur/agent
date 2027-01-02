import { Button } from "@rokartur/ui/button";
import { useState } from "react";
import { useTranslation } from "./internationalization";
import { composing } from "./keys";

export function SessionEffort({
  levels,
  current,
  enabled,
  pending,
  run,
}: {
  levels: string[];
  current: number;
  enabled: boolean;
  pending: boolean;
  run: (text: string) => void;
}) {
  const t = useTranslation();
  const [index, select] = useState(current);
  const [ultracode, toggle] = useState(enabled);
  const level = levels[index]!;
  const apply = (session: boolean) => {
    if (!pending)
      run(`/effort ${level} ${session || level === "max" ? "session" : "save"} ${ultracode ? "on" : "off"}`);
  };
  return (
    <div className="flex flex-col gap-3">
      <div
        role="radiogroup"
        aria-label={t("Effort level")}
        className="flex flex-wrap gap-1"
        onKeyDown={(event) => {
          if (
            pending ||
            composing(event.nativeEvent) ||
            event.altKey ||
            event.ctrlKey ||
            event.metaKey ||
            event.shiftKey
          )
            return;
          const key = event.key;
          let next = index;
          if (["ArrowUp", "ArrowLeft", "k", "h"].includes(key)) next = Math.max(0, index - 1);
          else if (["ArrowDown", "ArrowRight", "j", "l"].includes(key)) next = Math.min(levels.length - 1, index + 1);
          else if (/^[1-9]$/.test(key) && Number(key) <= levels.length) next = Number(key) - 1;
          else if (key === "Tab") toggle((value) => !value);
          else if (key === "Enter" || key === "s") {
            if (!event.repeat) apply(key === "s");
          } else return;
          event.preventDefault();
          event.stopPropagation();
          select(next);
          event.currentTarget.querySelectorAll<HTMLButtonElement>('[role="radio"]')[next]?.focus();
        }}
      >
        {levels.map((name, i) => (
          <Button
            key={name}
            role="radio"
            tabIndex={i === index ? 0 : -1}
            aria-checked={i === index}
            disabled={pending}
            variant="ghost"
            size="sm"
            className="aria-checked:bg-selected aria-checked:text-foreground"
            onClick={() => select(i)}
          >
            {name}
          </Button>
        ))}
      </div>
      <label className="flex items-center gap-2">
        <input type="checkbox" checked={ultracode} disabled={pending} onChange={(e) => toggle(e.target.checked)} />
        Ultracode · {t("Request a workflow on every task in this thread")}
      </label>
      <p className="text-secondary">
        {t("Use arrows or a number to choose a level. Tab toggles Ultracode. Esc cancels.")}
      </p>
      <div className="flex gap-2">
        {level !== "max" && (
          <Button size="sm" disabled={pending} onClick={() => apply(false)}>
            {t("Save")} (Enter)
          </Button>
        )}
        <Button size="sm" variant="secondary" disabled={pending} onClick={() => apply(true)}>
          {t("This thread only")} (S)
        </Button>
      </div>
    </div>
  );
}
