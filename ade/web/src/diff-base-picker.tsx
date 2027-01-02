import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { Switch } from "@rokartur/ui/switch";
import { cn } from "cn";
import { useId, useMemo, useRef, useState, type KeyboardEvent, type ReactNode } from "react";
import { refChoices } from "./diff-refs";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";

/** The branch a diff is taken against, found by name; one that is also on a remote switches between the two. */
export function BasePicker({
  against,
  refs,
  onPick,
  label,
  className,
  children,
}: {
  against: string | null;
  refs: readonly string[];
  onPick: (against: string | null) => void;
  label: string;
  className?: string;
  children: ReactNode;
}) {
  const [open, setOpen] = useState(false);
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <PopoverTrigger aria-label={label} className={className}>
        {children}
      </PopoverTrigger>
      <PopoverContent className="w-72 max-w-(--available-width) overflow-hidden p-0">
        <RefList
          against={against}
          refs={refs}
          onPick={(next) => {
            onPick(next);
            setOpen(false);
          }}
          onSwitch={onPick}
        />
      </PopoverContent>
    </Popover>
  );
}

function RefList({
  against,
  refs,
  onPick,
  onSwitch,
}: {
  against: string | null;
  refs: readonly string[];
  onPick: (against: string | null) => void;
  onSwitch: (against: string) => void;
}) {
  const t = useTranslation();
  const id = useId();
  const list = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  const [at, setAt] = useState(0);
  const choices = useMemo(() => refChoices(refs), [refs]);
  const needle = query.trim().toLowerCase();
  const automatic = t("Automatic");
  const rows = [
    ...(automatic.toLowerCase().includes(needle) ? [{ label: automatic, value: null, both: undefined }] : []),
    ...choices
      .filter(({ label, remote }) => `${label} ${remote ?? ""}`.toLowerCase().includes(needle))
      .map(({ label, local, remote }) => ({
        label,
        value: against === remote && remote ? remote : (local ?? remote!),
        both: remote && { remote, local },
      })),
  ];
  const move = (next: number) => {
    setAt(next);
    list.current?.children[next]?.scrollIntoView({ block: "nearest" });
  };
  const onKeyDown = (event: KeyboardEvent) => {
    const row = rows[at];
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    if (step && rows.length) move((at + step + rows.length) % rows.length);
    else if (event.key === "Enter" && row) onPick(row.value);
    else return;
    event.preventDefault();
  };
  return (
    <>
      <div className="flex h-9 items-center gap-2 border-b border-border/70 px-3">
        <Icon name="search" className="size-3.5 flex-none text-muted" />
        <input
          role="combobox"
          aria-expanded
          aria-controls={id}
          aria-activedescendant={rows.length ? `${id}-${at}` : undefined}
          aria-label={t("Search refs...")}
          placeholder={t("Search refs...")}
          value={query}
          // oxlint-disable-next-line jsx-a11y/no-autofocus -- the popup opens to search, as T3's combobox does.
          autoFocus
          onChange={(event) => {
            setQuery(event.target.value);
            setAt(0);
          }}
          onKeyDown={onKeyDown}
          className="min-w-0 flex-1 bg-transparent text-sm placeholder:text-muted not-forced-colors:[--focus-outline-width:0px]"
        />
      </div>
      <div className="flex justify-between border-b border-border/70 pt-2 pr-3 pb-1.5 pl-9 text-[10px] font-medium tracking-wide text-muted uppercase">
        <span>{t("Branch")}</span>
        <span>{t("Remote")}</span>
      </div>
      <div ref={list} id={id} role="listbox" aria-label={t("Branch")} className="max-h-64 overflow-y-auto p-1">
        {rows.map(({ label, value, both }, index) => (
          <div
            key={value ?? ""}
            id={`${id}-${index}`}
            role="option"
            tabIndex={-1}
            aria-selected={value === against}
            onMouseMove={() => setAt(index)}
            onClick={() => onPick(value)}
            onKeyDown={onKeyDown}
            className={cn("flex h-7 items-center gap-2 rounded-md px-2 text-sm", index === at && "bg-surface-muted")}
          >
            <Icon name="check" className={cn("size-4 flex-none", value !== against && "invisible")} />
            <span className="min-w-0 flex-1 truncate" title={label}>
              {label}
            </span>
            {both &&
              (both.local ? (
                <span onClick={(event) => event.stopPropagation()} onKeyDown={(event) => event.stopPropagation()}>
                  <Switch
                    aria-label={t("Use remote version of {ref}", { ref: label })}
                    checked={against === both.remote}
                    onCheckedChange={(on) => onSwitch(on ? both.remote : both.local!)}
                  />
                </span>
              ) : (
                <span role="img" aria-label={t("Remote only")} title={t("Remote only")} className="text-muted">
                  <Icon name="check" className="size-3" />
                </span>
              ))}
          </div>
        ))}
      </div>
      {rows.length === 0 && <p className="px-3 pb-3 text-center text-sm text-muted">{t("No matching refs.")}</p>}
    </>
  );
}
