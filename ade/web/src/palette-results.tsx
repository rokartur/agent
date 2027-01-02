import { Kbd } from "@rokartur/ui/kbd";
import {
  CommandPaletteHeader,
  CommandPaletteInput,
  CommandPaletteSearchIcon,
  useCommandPalette,
  type CommandItem,
} from "@rokartur/ui/command-palette";
import { cn } from "cn";
import { useLayoutEffect, useRef, type ReactNode } from "react";
import { icons, surface, toolbar } from "virtual:icons";
import type { IconName, SurfaceIcon, ToolbarIcon } from "../icons";
import { brands } from "./brands";
import { FileGlyph } from "./file-glyph";
import { Brand, Icon, SurfaceGlyph, ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import { ease, ms, play } from "./motion";
import { PaletteList } from "./palette-list";
import { markLetters, markText, phrase, type Entry, type PaletteIcon, type Place } from "./palette-model";
import { ProjectMark, StatusGlyph } from "./sidebar-row";
import "./palette.css";

export function PaletteHeader({
  placeholder,
  back,
  children,
}: {
  placeholder: string;
  back?: () => void;
  /** Controls at the field's end. */
  children?: ReactNode;
}) {
  const t = useTranslation();
  const { inputRef } = useCommandPalette().state;
  return (
    <CommandPaletteHeader className="h-12 min-h-0 shrink-0 gap-0 border-0 px-4 py-0 focus-within:bg-transparent">
      {back ? (
        <button
          type="button"
          aria-label={t("Back")}
          className="palette-back"
          onClick={() => {
            back();
            inputRef.current?.focus();
          }}
        >
          <ToolbarGlyph name="arrow-left" />
        </button>
      ) : (
        <CommandPaletteSearchIcon className="mr-2 size-4 translate-x-0.5">
          <Icon name="search" />
        </CommandPaletteSearchIcon>
      )}
      <CommandPaletteInput placeholder={placeholder} className="palette-input" />
      {children}
    </CommandPaletteHeader>
  );
}

/**
 * The field's keys, ahead of the kit's: Escape and Backspace in an empty field go back, the arrows go round the ends,
 * and mod-C copies the highlighted thread unless text is selected. `restored` is what the view that shows now was left
 * with.
 */
export function PaletteKeys({
  onQuery,
  restored,
  back,
  close,
  copy,
}: {
  onQuery: (query: string) => void;
  restored: { query: string };
  back?: () => void;
  close: () => void;
  copy: (session: string) => void;
}) {
  const { state, actions } = useCommandPalette();
  const { query, inputRef, filtered, safeActiveIndex } = state;
  const session = (filtered[Math.max(safeActiveIndex, 0)] as Entry | undefined)?.session;
  useLayoutEffect(() => actions.setQuery(restored.query), [restored]);
  useLayoutEffect(() => onQuery(query), [query, onQuery]);
  useLayoutEffect(() => {
    const input = inputRef.current!;
    const intercept = (event: KeyboardEvent) => {
      if (event.isComposing) return;
      const take = (action: () => void) => {
        event.preventDefault();
        event.stopPropagation();
        action();
      };
      if (event.key === "Escape") return take(() => event.repeat || (back ?? close)());
      if (event.key === "Backspace" && !query && back) return take(back);
      const end = filtered.length - 1;
      if (event.key === "ArrowDown" && safeActiveIndex === end) return take(() => actions.setActiveIndex(0));
      if (event.key === "ArrowUp" && safeActiveIndex <= 0) return take(() => actions.setActiveIndex(end));
      const copies = event.key.toLowerCase() === "c" && (event.metaKey || event.ctrlKey);
      const selected = input.selectionStart !== input.selectionEnd || !!window.getSelection()?.toString();
      if (copies && !event.shiftKey && !event.altKey && session && !selected) take(() => copy(session));
    };
    input.addEventListener("keydown", intercept);
    return () => input.removeEventListener("keydown", intercept);
  }, [actions, back, close, copy, query, inputRef, session, filtered, safeActiveIndex]);
  return null;
}

/** Moves the list in from the side a level was opened or left to. After the list: its ref is set by then. */
export function PaletteLevel({ level }: { level: number }) {
  const { listRef } = useCommandPalette().state;
  const before = useRef(level);
  useLayoutEffect(() => {
    const steps = level - before.current;
    before.current = level;
    if (!steps) return;
    const from = { opacity: 0, translate: steps > 0 ? "12px" : "-12px" };
    play(listRef.current!, [from, {}], { duration: ms.fast, ease: ease.enter });
  }, [level, listRef]);
  return null;
}

const isTall = ({ place, below, disabled, description }: Entry) => !!(place || below || (disabled && description));
/** In rem, as `Row` and palette.css draw them. */
const SIZES = { heading: 1.75, gap: 0.375, row: (entry: Entry) => (isTall(entry) ? 3 : 2) };

export function PaletteResults({
  entries,
  empty,
  query,
  jumpKeys,
}: {
  entries: Entry[];
  empty: string;
  query: string;
  /** The caps of the key that chooses the nth row a number chooses. */
  jumpKeys: (place: number) => string[] | undefined;
}) {
  const t = useTranslation();
  return (
    <PaletteList
      entries={entries}
      label={t("Command results")}
      className="p-2"
      empty={<p className="px-6 py-8 text-center text-sm text-muted">{empty}</p>}
      sizes={SIZES}
      heading={(group) => (
        <span aria-hidden className="palette-heading">
          {t(group)}
        </span>
      )}
      row={(entry, number) => <Row entry={entry} keys={entry.jumps ? jumpKeys(number!) : entry.keys} query={query} />}
    />
  );
}

function Row({ entry, keys, query }: { entry: Entry; keys?: string[]; query: string }) {
  const { label, description, place, hit, said, pr, time, submenu, tag, previews, pin, disabled } = entry;
  const t = useTranslation();
  const below = entry.below || disabled;
  const tall = isTall(entry);
  return (
    <>
      <span className={cn("flex h-5 min-w-4 items-center justify-center text-muted", tall && "mt-1.5 self-start")}>
        <Leading entry={entry} />
      </span>
      <span className={cn("flex min-w-0 flex-1 flex-col", tall && "min-h-12 justify-center")}>
        <span className="flex min-w-0 items-center gap-1.5">
          <span className={cn("truncate text-sm", entry.file && query.trim() && "text-muted")}>
            <Marked parts={labelParts(entry, query)} />
          </span>
          {description && !below && (
            <span className="max-w-[45%] shrink-0 truncate text-xs text-muted/70">
              {entry.file ? <Marked parts={markLetters(description, query)} /> : description}
            </span>
          )}
          {hit && place && (
            <span className="max-w-[45%] shrink-0 truncate text-xs text-muted/70">
              {[place.project, place.host].filter(Boolean).join(" · ")}
            </span>
          )}
        </span>
        {hit ? (
          <span className="flex min-w-0 gap-1 text-xs text-muted/85">
            <span className={cn("shrink-0", said ? "text-info" : "text-success")}>
              {said ? t("You:") : t("Agent:")}
            </span>
            <span className="min-w-0 truncate">
              <Marked parts={markText(hit, phrase(query))} />
            </span>
          </span>
        ) : (
          place && <PlaceLine place={place} />
        )}
        {description && below && (
          <span className={cn("text-xs text-muted/70", !disabled && "truncate")}>{description}</span>
        )}
      </span>
      {pr && <span className="shrink-0 text-xs text-muted tabular-nums">#{pr}</span>}
      {tag && <span className="shrink-0 text-xs text-muted/70">{tag}</span>}
      {previews && (
        <span className="flex shrink-0 items-center gap-1" aria-hidden>
          {previews.map(([background, text, accent], index) => (
            <span
              key={index}
              className="size-3 rounded-full"
              style={{
                backgroundColor: background,
                backgroundImage: `radial-gradient(circle at 30% 25%, ${accent}, transparent 75%), radial-gradient(circle at 85% 90%, color-mix(in oklab, ${text} 45%, transparent), transparent 50%)`,
                boxShadow: "inset 0 0 0 1px color-mix(in srgb, var(--foreground) 14%, transparent)",
              }}
            />
          ))}
        </span>
      )}
      {pin && <Pin {...pin} name={label} />}
      {time && <span className="min-w-12 shrink-0 text-right text-xs text-muted/70 tabular-nums">{time}</span>}
      {keys && !disabled && (
        <span className="flex shrink-0 items-center gap-1">
          {keys.map((key) => (
            <Cap key={key}>{key}</Cap>
          ))}
        </span>
      )}
      {submenu && !disabled && (
        <span className="-mr-0.5 flex text-muted/70">
          <Icon name="chevron-right" />
        </span>
      )}
    </>
  );
}

function labelParts({ label, file, strong }: Entry, query: string) {
  if (file) return markLetters(label, query);
  if (!strong) return [{ text: label, hit: false }];
  const at = label.lastIndexOf(strong);
  return [
    { text: label.slice(0, at), hit: false },
    { text: strong, hit: true },
    { text: label.slice(at + strong.length), hit: false },
  ];
}

function Leading({ entry }: { entry: Entry }) {
  if (entry.status) return <StatusGlyph status={entry.status} />;
  if (entry.mark) return <ProjectMark label={entry.mark.label} icon={entry.mark.icon} className="size-4" />;
  if (entry.file) return <FileGlyph name={entry.label} />;
  return entry.icon && <Glyph name={entry.icon} />;
}

function Glyph({ name }: { name: PaletteIcon }) {
  if (name in icons) return <Icon name={name as IconName} />;
  if (name in toolbar) return <ToolbarGlyph name={name as ToolbarIcon} />;
  if (name in surface) return <SurfaceGlyph name={name as SurfaceIcon} />;
}

export function Marked({ parts }: { parts: { text: string; hit: boolean }[] }) {
  return parts.map((part, index) =>
    part.hit ? (
      <mark key={index} className="bg-transparent font-semibold text-foreground">
        {part.text}
      </mark>
    ) : (
      part.text
    ),
  );
}

/** The pin of a project's row. The pin shortcut presses it on the highlighted row, so it is out of the tab order. */
function Pin({ pinned, toggle, name }: { pinned: boolean; toggle: () => void; name: string }) {
  const t = useTranslation();
  return (
    <span
      aria-hidden
      data-pinned={pinned}
      title={pinned ? t("Unpin {name}", { name }) : t("Pin {name}", { name })}
      className="palette-pin"
      onClick={(event) => {
        event.stopPropagation();
        toggle();
      }}
    >
      <Icon name="pin" className="size-3.5" />
      {pinned && <Icon name="pin-off" className="size-3.5" />}
    </span>
  );
}

function PlaceLine({ place }: { place: Place }) {
  const t = useTranslation();
  return (
    <span className="palette-place flex min-w-0 items-center gap-1 text-xs text-muted/70">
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

// A fragment, as the kit draws a plain "Enter" as its symbol.
const Cap = ({ children }: { children: ReactNode }) => (
  <Kbd>
    <>{children}</>
  </Kbd>
);

const Hint = ({ keys, children }: { keys: ReactNode[]; children: ReactNode }) => (
  <span className="flex items-center gap-1">
    {keys.map((key, index) => (
      <Cap key={index}>{key}</Cap>
    ))}
    {children}
  </span>
);

export function PaletteFooter({
  enter,
  back,
  backspace,
  copyKeys,
  status,
  close,
}: {
  /** What Enter does. */
  enter: string;
  back?: () => void;
  /** Whether to say that Backspace goes back. */
  backspace: boolean;
  /** The key that copies the highlighted thread. */
  copyKeys: string[];
  /** Said at the footer's end. */
  status?: string;
  close: () => void;
}) {
  const t = useTranslation();
  const { state, actions } = useCommandPalette();
  const active = state.filtered[Math.max(state.safeActiveIndex, 0)] as CommandItem | undefined;
  const unlit = state.safeActiveIndex < 0 && state.filtered.length > 0;
  // Enter runs the first row until another is walked to, so it is lit from the start.
  useLayoutEffect(() => {
    if (unlit) actions.setActiveIndex(0);
  });
  return (
    <footer className="flex shrink-0 items-center justify-between gap-2 border-t border-foreground/7 bg-foreground/2.5 px-4 py-2.5 text-sm font-medium text-muted">
      <span className="flex min-w-0 flex-wrap items-center gap-x-3 gap-y-1.5">
        <Hint
          keys={[
            <Icon key="up" name="arrow-up" className="size-3" />,
            <Icon key="down" name="arrow-down" className="size-3" />,
          ]}
        >
          {t("Navigate")}
        </Hint>
        <Hint keys={["Enter"]}>{enter}</Hint>
        {(active as Entry | undefined)?.session && (
          <span className="max-sm:hidden">
            <Hint keys={copyKeys}>{t("Copy thread")}</Hint>
          </span>
        )}
        {back && backspace && <Hint keys={["Backspace"]}>{t("Back")}</Hint>}
        <button
          type="button"
          aria-label={back ? t("Back") : t("Close command palette")}
          className="rounded-sm"
          onClick={() => {
            (back ?? close)();
            state.inputRef.current?.focus();
          }}
        >
          <Hint keys={["Esc"]}>{back ? t("Back") : t("Close")}</Hint>
        </button>
      </span>
      {status && (
        <span role="status" className="shrink-0 text-xs font-normal">
          {status}
        </span>
      )}
    </footer>
  );
}
