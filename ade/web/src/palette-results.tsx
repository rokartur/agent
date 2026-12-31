import {
  CommandPaletteEmpty,
  CommandPaletteGroupLabel,
  CommandPaletteHeader,
  CommandPaletteInput,
  CommandPaletteItem,
  CommandPaletteSearchIcon,
  useCommandPalette,
  type CommandItem,
} from "@rokartur/ui/command-palette";
import { cn } from "cn";
import { useLayoutEffect, type ReactNode } from "react";
import { icons, surface, toolbar } from "virtual:icons";
import type { IconName, SurfaceIcon, ToolbarIcon } from "../icons";
import { brands } from "./brands";
import { Brand, Icon, SurfaceGlyph, ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import type { Entry, PaletteIcon, Place } from "./palette-model";
import { ProjectMark } from "./sidebar-row";
import "./palette.css";

/** The whole is 420 px at most, the field and the footer with it. */
export const LIST = "max-h-[max(6rem,min(330px,70dvh-88px))] p-2";

export function PaletteHeader({ placeholder }: { placeholder: string }) {
  return (
    <CommandPaletteHeader className="palette-header h-[2.875rem] min-h-0 border-0 px-[17px] py-0 focus-within:bg-transparent">
      <CommandPaletteSearchIcon className="size-4">
        <Icon name="search" />
      </CommandPaletteSearchIcon>
      <CommandPaletteInput placeholder={placeholder} />
    </CommandPaletteHeader>
  );
}

export function PaletteEmpty({ children }: { children?: string }) {
  const t = useTranslation();
  return (
    <CommandPaletteEmpty className="py-8 text-center text-sm text-muted">
      <span>{children ?? t("No matching actions.")}</span>
    </CommandPaletteEmpty>
  );
}

export function PaletteResults({
  queryChanged,
  back,
  warning,
}: {
  queryChanged: (query: string) => void;
  back?: () => void;
  warning?: boolean;
}) {
  const t = useTranslation();
  const { state } = useCommandPalette();
  const { query, inputRef, filtered, safeActiveIndex, inputId } = state;
  useLayoutEffect(() => queryChanged(query), [query, queryChanged]);
  useLayoutEffect(() => {
    const input = inputRef.current;
    if (!input) return;
    const intercept = (event: KeyboardEvent) => {
      if (event.isComposing) return;
      if (event.key === "Backspace" && !query && back) {
        event.preventDefault();
        event.stopPropagation();
        back();
        return;
      }
      if (event.key === "Enter" && (filtered[safeActiveIndex < 0 ? 0 : safeActiveIndex] as Entry | undefined)?.reason) {
        event.preventDefault();
        event.stopPropagation();
      }
    };
    input.addEventListener("keydown", intercept);
    return () => input.removeEventListener("keydown", intercept);
  }, [back, query, inputRef, filtered, safeActiveIndex]);
  return (
    <>
      {back && (
        <button
          type="button"
          className="self-start px-4 py-1 text-xs text-secondary hover:text-foreground"
          onClick={back}
        >
          ← Back
        </button>
      )}
      <div
        ref={state.listRef}
        id={inputId + "-results"}
        role="listbox"
        aria-label={t("Command results")}
        className={cn("relative overflow-auto overscroll-contain", LIST)}
      >
        {!filtered.length && <PaletteEmpty>{t("No matching commands, projects, or threads.")}</PaletteEmpty>}
        {[...state.groups].map(([group, rows]) => (
          <div key={group} role="group" aria-label={t(group)} className="[&+&]:mt-1.5">
            <CommandPaletteGroupLabel>{t(group)}</CommandPaletteGroupLabel>
            {rows.map(({ item, index }) => {
              const { reason, submenu } = item as Entry;
              return (
                <CommandPaletteItem
                  key={item.id}
                  item={item}
                  index={index}
                  disabled={!!reason}
                  aria-disabled={!!reason}
                  aria-haspopup={submenu ? "listbox" : undefined}
                  title={reason}
                >
                  {paletteRow(item)}
                </CommandPaletteItem>
              );
            })}
          </div>
        ))}
      </div>
      {warning && (
        <p role="status" className="px-3 text-xs text-secondary">
          Some sessions could not be searched.
        </p>
      )}
    </>
  );
}

export const paletteRow = (item: CommandItem) => <Row entry={item as Entry} />;

function Row({ entry }: { entry: Entry }) {
  const { icon, label, description, reason, place, under, time, keys, submenu } = entry;
  const tall = reason || place || under;
  return (
    <>
      {icon && (
        <span className={cn("flex h-5 items-center text-muted", tall && "mt-1.5 self-start")}>
          <Glyph name={icon} />
        </span>
      )}
      <span className={cn("flex min-w-0 flex-1 flex-col", tall && "min-h-12 justify-center")}>
        <span className="flex min-w-0 items-center gap-1.5">
          <span className="truncate text-sm">{label}</span>
          {!tall && description && (
            <span className="max-w-[45%] shrink-0 truncate text-xs text-muted/80">{description}</span>
          )}
        </span>
        {reason ? (
          <span className="truncate text-xs text-muted/80">{reason}</span>
        ) : place ? (
          <PlaceLine place={place} />
        ) : (
          under && <span className="truncate text-xs text-muted/80">{description}</span>
        )}
      </span>
      {time && <span className="min-w-12 shrink-0 text-right text-xs text-muted/80 tabular-nums">{time}</span>}
      {keys && (
        <span className="flex shrink-0 items-center gap-1">
          {keys.map((key) => (
            <Cap key={key} className="bg-foreground/7 text-muted">
              {key}
            </Cap>
          ))}
        </span>
      )}
      {submenu && (
        <span className="-mr-0.5 flex text-muted/80">
          <Icon name="chevron-right" />
        </span>
      )}
    </>
  );
}

function Glyph({ name }: { name: PaletteIcon }) {
  if (name in icons) return <Icon name={name as IconName} />;
  if (name in toolbar) return <ToolbarGlyph name={name as ToolbarIcon} />;
  if (name in surface) return <SurfaceGlyph name={name as SurfaceIcon} />;
}

function PlaceLine({ place }: { place: Place }) {
  const t = useTranslation();
  return (
    <span className="palette-place flex min-w-0 items-center gap-1 text-xs text-muted/80">
      {place.project && (
        <Part>
          <ProjectMark label={place.project} icon={place.mark} scratch={place.scratch} className="size-3" />
          <span className="truncate">{place.project}</span>
        </Part>
      )}
      <Part>
        <span className="truncate">{place.host || t("Local")}</span>
      </Part>
      {place.branch && (
        <Part>
          {place.worktree ? (
            <SurfaceGlyph name="folder-tree" className="size-3" />
          ) : (
            <Icon name="folder" className="size-3" />
          )}
          <span className="truncate">{place.branch}</span>
        </Part>
      )}
      {place.agent && (
        <Part>
          <span role="img" aria-label={place.agent} className="flex">
            <Brand name={brands[place.agent] ? place.agent : "agent"} className="size-3" />
          </span>
        </Part>
      )}
      {place.current && (
        <Part>
          <span className="truncate">{t("Current thread")}</span>
        </Part>
      )}
    </span>
  );
}

const Part = ({ children }: { children: ReactNode }) => (
  <span className="flex min-w-0 items-center gap-1">{children}</span>
);

function Cap({ className, children }: { className?: string; children: ReactNode }) {
  return (
    <kbd
      className={cn(
        "flex h-5 min-w-5 shrink-0 items-center justify-center rounded-sm bg-foreground/8 px-1 font-sans text-xs font-medium text-foreground",
        className,
      )}
    >
      {children}
    </kbd>
  );
}

export function PaletteFooter({ nested, close }: { nested?: boolean; close: () => void }) {
  const t = useTranslation();
  const { state, actions } = useCommandPalette();
  const unlit = state.safeActiveIndex < 0 && state.filtered.length > 0;
  // Enter runs the first row until another is walked to, so it is lit from the start.
  useLayoutEffect(() => {
    if (unlit) actions.setActiveIndex(0);
  });
  return (
    <footer className="flex flex-wrap items-center gap-x-3 gap-y-1.5 border-t border-foreground/7 bg-foreground/2.5 px-4 py-2.5 text-sm font-medium text-muted">
      <span className="flex items-center gap-1">
        <Cap>
          <Icon name="arrow-up" className="size-3" />
        </Cap>
        <Cap>
          <Icon name="arrow-down" className="size-3" />
        </Cap>
        Navigate
      </span>
      <span className="flex items-center gap-1">
        <Cap>Enter</Cap>
        Select
      </span>
      {nested && (
        <span className="flex items-center gap-1">
          <Cap>Backspace</Cap>
          {t("Back")}
        </span>
      )}
      <button
        type="button"
        aria-label={t("Close command palette")}
        className="flex items-center gap-1 rounded-sm"
        onClick={close}
      >
        <Cap>Esc</Cap>
        {t("Close")}
      </button>
    </footer>
  );
}
