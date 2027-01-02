import type { IconName } from "../icons";
import { STEP, type Reveal } from "./diff-context";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

/** The row that stands for unchanged lines a diff leaves out. `lines` is undefined at the end of a file not read yet. */
export function DiffGap({
  lines,
  at,
  onReveal,
}: {
  lines: number | undefined;
  at: "start" | "middle" | "end";
  onReveal?: (how: Reveal) => void;
}) {
  const t = useTranslation();
  const label =
    lines === undefined
      ? t("More unchanged context may be available")
      : t(lines === 1 ? "{count} unmodified line" : "{count} unmodified lines", { count: lines });
  const button = (how: Reveal, icon: IconName, name: string) => (
    <button
      type="button"
      aria-label={name}
      title={name}
      onClick={() => onReveal!(how)}
      className="flex h-6 min-w-4 flex-1 items-center justify-center hover:bg-foreground/8 hover:text-foreground"
    >
      <Icon name={icon} className="size-3.5" />
    </button>
  );
  const several = lines !== undefined && lines > STEP;
  return (
    <div className="mx-2 flex h-6 items-center overflow-hidden rounded-md bg-foreground/3 text-[11px] leading-4 text-foreground/50">
      <span className="box-content flex h-6 w-8 flex-none border-e-2 border-background">
        {onReveal &&
          (at === "middle" && !several ? (
            button("all", "chevrons-up-down", t("Expand all"))
          ) : (
            <>
              {at !== "start" && button("down", "chevron-down", t("Expand down"))}
              {at !== "end" && button("up", "chevron-up", t("Expand up"))}
            </>
          ))}
      </span>
      <span className="min-w-0 flex-1 truncate ps-2">{label}</span>
      {onReveal && several && (
        <button
          type="button"
          onClick={() => onReveal("all")}
          className="h-6 flex-none px-2 hover:bg-foreground/8 hover:text-foreground"
        >
          {t("Expand all")}
        </button>
      )}
    </div>
  );
}
