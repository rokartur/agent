import { Button, buttonClass } from "@rokartur/ui/button";
import { Kbd } from "@rokartur/ui/kbd";
import { Menu, MenuContent, MenuItem, MenuTrigger } from "@rokartur/ui/menu";
import { motionTokens } from "@rokartur/ui/motion";
import { Popover, PopoverContent, PopoverTrigger } from "@rokartur/ui/popover";
import { usePromptInput } from "@rokartur/ui/prompt-input";
import { RowLight } from "@rokartur/ui/row-light";
import { matchesKeyboardEvent } from "@tanstack/react-hotkeys";
import { cn } from "cn";
import { motion, useReducedMotion } from "motion/react";
import {
  Fragment,
  useContext,
  useId,
  useLayoutEffect,
  useRef,
  useState,
  type ComponentProps,
  type KeyboardEvent,
  type RefObject,
} from "react";
import { openUsage, PlanLabel } from "./chatgpt-plan";
import { choiceLabel, modelProvider, neighbour, twinNames, type Choice } from "./composer-models";
import { useTranslation } from "./internationalization";
import type { ConfigOption } from "./ipc";
import { Icon, ToolbarGlyph } from "./icon";
import { composing, labelParts, useKeys, type CommandId } from "./keys";
import { useKeyContextValues } from "./keys-context";
import { LimitLine, useModelLimits } from "./model-limits-line";
import { Bolts, ModelLogo } from "./model-logo";
import { favoriteRows, isCustom, isHidden, orderedModels, useModelPreferences } from "./model-preferences";
import { ParallelContext } from "./parallel-models";
import { PickerButton } from "./picker-button";
import { Tip } from "./tooltip";

const menus = new Map<HTMLTextAreaElement, () => void>();
let control: ((id: CommandId) => void) | undefined;

export function isModelCommand(id: CommandId) {
  return id === "ade::PickModel" || id.startsWith("modelPicker.");
}

// TanStack's window dispatcher has already resolved the user's keybindings and context.
export function runModelCommand(id: CommandId, session?: string | null) {
  if (id !== "ade::PickModel") return control?.(id);
  for (const [field, toggle] of menus) {
    if (field.closest<HTMLElement>("[data-thread]")?.dataset.thread !== session || !field.getClientRects().length)
      continue;
    toggle();
    return;
  }
}

function useModelMenu(field: RefObject<HTMLTextAreaElement | null>, enabled: boolean) {
  const [open, setOpen] = useState(false);
  useLayoutEffect(() => {
    const node = field.current;
    if (!node || !enabled) return;
    menus.set(node, () => {
      if (!open && (node.closest("[inert]") || document.querySelector("[aria-modal=true]"))) return;
      setOpen(!open);
    });
    return () => {
      menus.delete(node);
    };
  });
  return { open, setOpen };
}

type Props = {
  /** The session, whose agent tells of its own limits. */
  session: string;
  /** Agent's own CLI: it has an account for each provider. */
  builtIn: boolean;
  /** The name the agent's model choices are kept under. */
  provider: string;
  option: ConfigOption;
  /** How fast the answers come, chosen under the models. */
  speed?: ConfigOption;
  chatgpt?: boolean;
  onOption: (option: ConfigOption, value: string) => void;
  onProviders?: () => void;
};

/** The model's button and its popover: the providers in a rail, a search over the models, and the speed under both. */
export function ModelPicker(props: Props) {
  const { option, speed } = props;
  const { disabled, textareaRef } = usePromptInput("ModelPicker");
  const { open, setOpen } = useModelMenu(textareaRef, !disabled);
  const search = useRef<HTMLInputElement>(null);
  const current = option.choices.find((choice) => choice.value === option.current);
  const shown = current ? choiceLabel(current) : option.current;
  return (
    <Popover open={open} onOpenChange={setOpen}>
      <Tip label={shown} command="ade::PickModel" off={open}>
        <PopoverTrigger
          disabled={disabled}
          render={
            <PickerButton
              name={`${option.name}: ${shown}`}
              icon={current && <ModelLogo choice={current} size={14} />}
              label={shown}
              after={speed && <Bolts speed={speed.current} />}
            />
          }
        />
      </Tip>
      <PopoverContent
        side="top"
        align="start"
        sideOffset={8}
        aria-label={option.name}
        initialFocus={() => search.current}
        finalFocus={() => textareaRef.current}
        className="flex max-h-(--available-height) w-[min(360px,90vw)] max-w-none flex-col overflow-hidden p-0"
        // The keyboard stays in the search, and the composer's own keys stay out of it.
        onMouseDown={(event) => {
          if (!(event.target instanceof HTMLInputElement)) event.preventDefault();
        }}
        onKeyDown={(event) => {
          if (event.key !== "Escape") event.stopPropagation();
        }}
      >
        <ModelBrowser {...props} search={search} close={() => setOpen(false)} />
      </PopoverContent>
    </Popover>
  );
}

const HEADING = 26;
const HIGHEST = 346;
/** `head`: the search with the line under it, and the padding of the list. `mark`: where the first tab's mark starts. */
const MOUSE = { row: 34, tab: 40, head: 43 + 16, mark: 12 };
/** The `pointer-coarse` sizes below. */
const TOUCH = { row: 46, tab: 48, head: 55 + 16, mark: 16 };

type Listed = { recent: Choice[]; rest: Choice[]; hidden: Choice[]; more: boolean };

function listHeight({ recent, rest, hidden, more }: Listed, row: number) {
  const headings = recent.length ? 1 + Number(rest.length > 0) : 0;
  return (recent.length + rest.length + hidden.length + Number(more)) * row + headings * HEADING;
}

const plain = (event: KeyboardEvent) => !event.altKey && !event.ctrlKey && !event.metaKey && !event.shiftKey;

export function ModelBrowser({
  session,
  builtIn,
  provider: agent,
  option,
  speed,
  chatgpt,
  onOption,
  onProviders,
  search,
  close,
}: Props & { search: RefObject<HTMLInputElement | null>; close: () => void }) {
  useKeyContextValues({ modelPickerOpen: true });
  const t = useTranslation();
  const keys = useKeys();
  const parallel = useContext(ParallelContext);
  const { pref, starred, recent, save } = useModelPreferences(agent, true);
  const limits = useModelLimits(session, builtIn);
  const rail = useRef<HTMLDivElement>(null);
  const list = useRef<HTMLDivElement>(null);
  const [query, setQuery] = useState("");
  /** The row the arrow keys or the pointer went to; null is where the list starts. */
  const [gone, setGone] = useState<number | null>(null);
  /** The hidden models of the provider are shown too. */
  const [more, setMore] = useState(false);
  /** The model whose own menu is open. */
  const [managed, setManaged] = useState<string | null>(null);

  const rows = orderedModels(option, pref, starred);
  const [provider, setProvider] = useState(() => {
    const chosen = rows.find((row) => row.value === option.current) ?? rows[0];
    return chosen ? modelProvider(chosen) : "";
  });
  const tabs = ["", ...new Set(rows.map(modelProvider))];
  const tabOf = (name: string): Listed => {
    if (!name) {
      const { recent: used, favorites } = favoriteRows(rows, recent, starred);
      return { recent: used, rest: favorites, hidden: [], more: false };
    }
    const hidden = option.choices.filter(
      (choice) => isHidden(choice, pref) && choice.value !== option.current && modelProvider(choice) === name,
    );
    return {
      recent: [],
      rest: rows.filter((row) => modelProvider(row) === name),
      hidden: more && name === provider ? hidden : [],
      more: hidden.length > 0,
    };
  };
  const match = query.trim().toLowerCase();
  const listed: Listed = match
    ? {
        recent: [],
        rest: rows.filter((row) =>
          [row.name, row.value, row.description].some((words) => words.toLowerCase().includes(match)),
        ),
        hidden: [],
        more: false,
      }
    : tabOf(provider);
  const models = [...listed.recent, ...listed.rest, ...listed.hidden];
  const count = models.length + Number(listed.more);
  const currentAt = match ? -1 : models.findIndex((row) => row.value === option.current);
  const at = gone !== null && gone < count ? gone : Math.max(0, currentAt);
  const twins = twinNames(models);
  // As high as its longest tab, so that going through them does not move it.
  const size = matchMedia("(pointer: coarse)").matches ? TOUCH : MOUSE;
  /** Where the mark beside the rail's tab at `place` starts. A line stands under the favorites. */
  const markTop = (place: number) => size.mark + place * size.tab + (place > 0 ? 5 : 0);
  const longest = Math.max(size.row, ...tabs.map((name) => listHeight(tabOf(name), size.row)));
  const height = Math.min(HIGHEST, Math.max(size.head + longest, markTop(tabs.length) + size.tab));

  // The pointer moves the row without moving the list.
  const follows = useRef(true);
  useLayoutEffect(() => {
    if (follows.current) list.current?.querySelector("[data-highlighted]")?.scrollIntoView({ block: "nearest" });
    follows.current = false;
  }, [at, provider, query, more]);
  const goTo = (place: number | null) => {
    follows.current = true;
    setGone(place);
  };
  const showProvider = (name: string) => {
    setQuery("");
    setProvider(name);
    setMore(false);
    goTo(null);
    search.current?.focus();
  };
  const showMore = () => {
    const hidden = option.choices.filter(
      (choice) => rows.every((row) => row.value !== choice.value) && modelProvider(choice) === provider,
    ).length;
    goTo(more ? count - hidden - 1 : count + hidden - 1);
    setMore(!more);
  };
  const star = (value: string) => {
    if (!save.isPending) save.mutate({ star: value });
  };
  const hide = (value: string) =>
    save.mutate({
      hidden: pref.hidden.includes(value) ? pref.hidden.filter((name) => name !== value) : [...pref.hidden, value],
    });
  const move = (value: string, step: 1 | -1) => {
    const to = neighbour(rows, starred, value, step);
    if (to === null) return;
    const order = rows.map((row) => row.value);
    order[to - step] = order[to]!;
    order[to] = value;
    save.mutate({ order: [...order, ...pref.order.filter((id) => !order.includes(id))] });
  };
  const pick = (value: string, several: boolean) => {
    if (several && parallel?.enabled) {
      parallel.toggle(option, value);
      return;
    }
    parallel?.clear();
    onOption(option, value);
    close();
  };
  const goToRail = () => rail.current?.querySelector<HTMLButtonElement>("[aria-pressed=true]")?.focus();

  useLayoutEffect(() => {
    const handle = (id: CommandId) => {
      if (id === "modelPicker.previousProvider" || id === "modelPicker.nextProvider") {
        const step = id === "modelPicker.nextProvider" ? 1 : -1;
        showProvider(tabs[(tabs.indexOf(provider) + step + tabs.length) % tabs.length]!);
      } else if (id.startsWith("modelPicker.jump.")) {
        const model = models[Number(id.at(-1)) - 1];
        if (model) pick(model.value, false);
      }
    };
    control = handle;
    return () => {
      if (control === handle) control = undefined;
    };
  });

  const onSearchKey = (event: KeyboardEvent<HTMLInputElement>) => {
    if (composing(event.nativeEvent)) return;
    const model = models[at]?.value;
    const shifted = event.shiftKey && !event.altKey && !event.ctrlKey && !event.metaKey;
    if (matchesKeyboardEvent(event.nativeEvent, "Mod+D")) {
      if (model && !event.repeat) star(model);
    } else if (event.key === "Enter" && (plain(event) || shifted)) {
      if (event.repeat || at >= count) return event.preventDefault();
      if (model) pick(model, shifted);
      else showMore();
    } else if ((event.key === "Tab" && shifted) || (event.key === "ArrowLeft" && plain(event) && !query)) goToRail();
    else if (event.key === "ArrowRight" && plain(event) && !query) setManaged(model ?? null);
    else if ((event.key === "ArrowDown" || event.key === "ArrowUp") && plain(event)) {
      if (count) goTo((at + (event.key === "ArrowDown" ? 1 : -1) + count) % count);
    } else return;
    event.preventDefault();
  };
  const onRailKey = (event: KeyboardEvent<HTMLElement>) => {
    if (composing(event.nativeEvent) || !plain(event)) return;
    const buttons = [...event.currentTarget.querySelectorAll<HTMLButtonElement>("[aria-pressed]")];
    const from = buttons.findIndex((button) => button === event.target);
    if (from < 0) return;
    if (event.key === "ArrowRight") search.current?.focus();
    else if (event.key === "ArrowDown" || event.key === "ArrowUp")
      buttons[(from + (event.key === "ArrowDown" ? 1 : -1) + buttons.length) % buttons.length]!.focus();
    else return;
    event.preventDefault();
  };

  const row = (choice: Choice, place: number) => {
    const { value, description } = choice;
    const name = choiceLabel(choice);
    const chosen = place === at;
    const current = value === option.current;
    const favorite = starred.has(value);
    const hidden = isHidden(choice, pref);
    const checked = parallel?.values.length ? parallel.values.includes(value) : current;
    // The mark says whose it is; two of one name are told apart by the rest of what is known.
    const second = hidden && current ? t("Hidden · in use") : twins.has(name) ? description : "";
    const jump = place < 9 ? keys.get(`modelPicker.jump.${place + 1}` as CommandId) : null;
    return (
      <div
        role="menuitemradio"
        aria-checked={checked}
        aria-label={name}
        data-model-picker-row=""
        data-parallel-selected={parallel?.values.includes(value) || undefined}
        {...rowProps(chosen, place)}
        onClick={(event) => pick(value, event.shiftKey)}
        onContextMenu={(event) => {
          event.preventDefault();
          setGone(place);
          setManaged(value);
        }}
      >
        <span className={current ? undefined : "opacity-85"}>
          <ModelLogo choice={choice} size={16} />
        </span>
        <span className="flex min-w-0 flex-1 items-center gap-2" title={second ? undefined : description || undefined}>
          <span className="flex min-w-0 flex-col">
            <span className="truncate">{name}</span>
            {second && <span className="truncate text-xs text-muted">{second}</span>}
          </span>
          {checked && <Icon name="check" className="size-3.5" />}
        </span>
        {/* A press on these is not one on the row. */}
        <span className="flex shrink-0 items-center gap-1" onClick={(event) => event.stopPropagation()}>
          {(chosen || managed === value) && (
            <Menu open={managed === value} onOpenChange={(open) => setManaged(open ? value : null)}>
              <MenuTrigger
                render={<SmallButton tabIndex={-1} aria-label={t("Manage {model}", { model: name })} />}
                className="text-muted"
              >
                <Icon name="ellipsis" className="size-3.5" />
              </MenuTrigger>
              <MenuContent side="right" align="start" finalFocus={() => search.current}>
                <MenuItem disabled={neighbour(rows, starred, value, -1) === null} onSelect={() => move(value, -1)}>
                  {t("Move up")}
                </MenuItem>
                <MenuItem disabled={neighbour(rows, starred, value, 1) === null} onSelect={() => move(value, 1)}>
                  {t("Move down")}
                </MenuItem>
                {!isCustom(choice) && (
                  <MenuItem onSelect={() => hide(value)}>{t(hidden ? "Show model" : "Hide model")}</MenuItem>
                )}
              </MenuContent>
            </Menu>
          )}
          <Tip label={t(favorite ? "Remove from favorites" : "Add to favorites")}>
            <SmallButton
              tabIndex={-1}
              aria-label={t(favorite ? "Unfavorite {model}" : "Favorite {model}", { model: name })}
              className={cn(favorite ? "text-warning" : "text-muted", !chosen && !favorite && "opacity-0")}
              onClick={() => star(value)}
            >
              <Icon name={favorite ? "star-fill" : "star"} className="size-3.5" />
            </SmallButton>
          </Tip>
          {jump && (
            <Kbd size="sm" className="pointer-coarse:hidden">
              {labelParts(jump).join("")}
            </Kbd>
          )}
        </span>
      </div>
    );
  };
  const rowProps = (chosen: boolean, place: number) => ({
    "data-highlighted": chosen ? "" : undefined,
    className:
      "relative flex min-h-8 shrink-0 scroll-my-2 items-center gap-2 rounded-control px-2 pointer-coarse:min-h-11",
    onPointerMove: () => {
      if (place !== at && managed === null) setGone(place);
    },
  });
  const heading = (words: string) => <div className="h-6.5 shrink-0 px-2 pt-1.5 text-xs text-muted">{t(words)}</div>;

  const limited = rows.some(limits.shows);
  const limitOf = models[at] ?? option.choices.find((choice) => choice.value === option.current);
  const error = save.error ?? limits.error;
  return (
    <div data-model-picker-content="" className="flex min-h-0 flex-col text-sm">
      <div className="flex min-h-0" style={{ height }}>
        <div className="flex w-11 shrink-0 flex-col bg-surface-muted/30 pointer-coarse:w-13" onKeyDown={onRailKey}>
          <div
            ref={rail}
            role="toolbar"
            aria-label={t("Model providers")}
            aria-orientation="vertical"
            className="relative flex min-h-0 flex-1 flex-col gap-1 overflow-y-auto p-1 [scrollbar-width:none]"
          >
            {tabs.map((name) => {
              const first = rows.find((each) => modelProvider(each) === name);
              const label = name || t("Favorites");
              return (
                <Fragment key={name}>
                  <Tip label={label} side="left">
                    <RailButton
                      aria-label={label}
                      aria-pressed={name === provider}
                      tabIndex={name === provider ? 0 : -1}
                      onClick={() => showProvider(name)}
                    >
                      {first ? <ModelLogo choice={first} size={20} /> : <Icon name="star-fill" className="size-5" />}
                    </RailButton>
                  </Tip>
                  {!name && <div className="h-px shrink-0 bg-border/70" />}
                </Fragment>
              );
            })}
            {!match && tabs.includes(provider) && (
              <span
                aria-hidden
                className="absolute top-0 right-1 h-5 w-[3px] rounded-full bg-accent transition-transform duration-(--duration-spring) ease-spring motion-reduce:transition-none"
                style={{ transform: `translateY(${markTop(tabs.indexOf(provider))}px)` }}
              />
            )}
          </div>
          {onProviders && (
            <div className="shrink-0 px-1 pb-1">
              <Tip label={t("Add provider")} side="left">
                <RailButton
                  aria-label={t("Add provider")}
                  className="text-muted"
                  onClick={() => {
                    close();
                    onProviders();
                  }}
                >
                  <ToolbarGlyph name="plus" className="size-5" />
                </RailButton>
              </Tip>
            </div>
          )}
        </div>
        <div className="flex min-w-0 flex-1 flex-col border-l border-border/70">
          <label className="mx-3 mt-2.5 flex h-8 shrink-0 items-center gap-1.5 border-b border-border/70 focus-within:border-ring pointer-coarse:h-11">
            <ToolbarGlyph name="search" className="size-4 text-muted" />
            <input
              ref={search}
              type="text"
              aria-label={t("Search models")}
              placeholder={t("Search models...")}
              autoComplete="off"
              autoCorrect="off"
              spellCheck={false}
              className="min-w-0 flex-1 bg-transparent placeholder:text-muted focus-visible:[--focus-outline-width:0px]"
              value={query}
              onChange={(event) => {
                setQuery(event.target.value);
                goTo(null);
              }}
              onKeyDown={onSearchKey}
            />
          </label>
          {error && (
            <p role="alert" className="px-5 pt-1.5 text-xs text-danger">
              {String(error)}
            </p>
          )}
          <div
            ref={list}
            role="menu"
            aria-label={t("Model")}
            className="relative flex min-h-0 flex-1 flex-col gap-0.5 overflow-y-auto p-2 pr-3"
          >
            <RowLight className="rounded-control" />
            {!count && (
              <p role="status" className="p-2 text-muted">
                {t(match ? "No models found" : "No favorites yet")}
              </p>
            )}
            {models.map((choice, place) => (
              <Fragment key={choice.value}>
                {listed.recent.length > 0 && place === 0 && heading("Recent")}
                {listed.recent.length > 0 && place === listed.recent.length && heading("Favorites")}
                {row(choice, place)}
              </Fragment>
            ))}
            {listed.more && (
              <div role="menuitem" aria-expanded={more} {...rowProps(at === count - 1, count - 1)} onClick={showMore}>
                <span className="text-muted">{t(more ? "Show less" : "Show more")}</span>
              </div>
            )}
          </div>
        </div>
      </div>
      {(speed || chatgpt || parallel?.enabled || limited) && (
        <div className="flex min-h-10 shrink-0 flex-wrap items-center gap-2 border-t border-border/70 px-3 py-2 text-xs">
          {limited && limitOf && (
            // Beside three speeds there is no room for it.
            <div className={speed && speed.choices.length > 2 ? "flex h-6 w-full items-center" : "contents"}>
              <LimitLine choice={limitOf} limits={limits} />
            </div>
          )}
          {speed && <Speeds option={speed} onPick={(value) => onOption(speed, value)} />}
          {chatgpt && (
            <div className="flex flex-1 items-center justify-between gap-2">
              <PlanLabel />
              <Button
                type="button"
                variant="ghost"
                size="xs"
                onClick={() => {
                  openUsage();
                  close();
                }}
              >
                <Icon name="external-link" className="size-3" />
                {t("Manage usage")}
              </Button>
            </div>
          )}
          {parallel?.enabled && (
            <span className="text-muted">{t("Shift-click models to run in separate worktrees.")}</span>
          )}
        </div>
      )}
    </div>
  );
}

function RailButton({ className, ...props }: ComponentProps<"button">) {
  return (
    <button
      type="button"
      className={cn(
        "press flex size-9 shrink-0 items-center justify-center rounded-control hover:bg-hover focus-visible:[--focus-outline-offset:-2px] pointer-coarse:size-11",
        className,
      )}
      {...props}
    />
  );
}

function SmallButton({ className, ...props }: ComponentProps<"button">) {
  return (
    <button
      type="button"
      className={cn(buttonClass({ variant: "ghost", size: "icon-xs" }), "press shrink-0", className)}
      {...props}
    />
  );
}

/** The speeds side by side. */
function Speeds({ option, onPick }: { option: ConfigOption; onPick: (value: string) => void }) {
  const t = useTranslation();
  const thumb = useId();
  const reduced = useReducedMotion();
  return (
    <div role="radiogroup" aria-label={t("Speed")} className="track isolate flex shrink-0 p-0.5">
      {option.choices.map((choice) => {
        const chosen = choice.value === option.current;
        const segment = (
          <button
            key={choice.value}
            type="button"
            role="radio"
            aria-checked={chosen}
            onClick={() => onPick(choice.value)}
            className="press relative flex h-6 items-center gap-1 rounded-md px-2 text-muted hover:text-foreground aria-checked:text-foreground pointer-coarse:h-11"
          >
            {chosen && (
              <motion.span
                aria-hidden
                layoutId={thumb}
                className="thumb absolute inset-0 -z-1"
                transition={reduced ? { duration: 0 } : motionTokens.spring.snappy}
              />
            )}
            <Bolts speed={choice.value} />
            {choiceLabel(choice)}
          </button>
        );
        return choice.description ? (
          <Tip key={choice.value} label={choice.description}>
            {segment}
          </Tip>
        ) : (
          segment
        );
      })}
    </div>
  );
}
