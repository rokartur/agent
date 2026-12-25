// The composer's pickers: the agent, and the agent's own (model, effort, permission mode and what else it offers). A
// wide composer shows each as a button with its menu. A narrow one folds them into one menu, after T3 Code's
// `CompactComposerControlsMenu.tsx` at 3f4e5a2, and the keys that step a picker go on working there.
import { useTranslation } from "./internationalization";
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuLabel,
  MenuItem,
  MenuSub,
  MenuSubTrigger,
  MenuSubContent,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@rokartur/ui/menu";
import { PromptInputSelect, usePromptInput } from "@rokartur/ui/prompt-input";
import { matchesKeyboardEvent, useHotkey } from "@tanstack/react-hotkeys";
import { ParallelContext, type Parallel } from "./parallel-models";
import { Fragment, useContext, useEffect, useRef, type ReactNode } from "react";
import { useDevicePreferences } from "./settings-store";
import { ChatGptPlanItems } from "./chatgpt-plan";
import { ModelBrowser, modelProvider, useModelMenu } from "./model-picker";
import { orderedModels, recordModel, useModelPreferences } from "./model-preferences";
import { Icon, SurfaceGlyph } from "./icon";
import { brandOf, ProviderMark } from "./usage-mark";
import type { ConfigOption } from "./ipc";

/** The keys that step a picker to its next choice, as in the gpui ADE. */
export const PICKER_SHORTCUTS: Record<string, string> = {
  mode: "mod+shift+a",
};

const FULL_ACCESS = new Set(["full-access", "bypassPermissions"]);
const PICKER_ICONS: Record<string, (option: ConfigOption) => ReactNode> = {
  thought_level: () => <SurfaceGlyph name="gauge" className="size-3.5" />,
  mode: ({ current }) => (
    <Icon name={FULL_ACCESS.has(current) ? "mode-full-access" : "mode-auto"} className="size-3.5" />
  ),
};

type Agent = { name: string; command: readonly string[] };

type Props = {
  /** Whether the pickers fold into one menu. */
  compact: boolean;
  parallel?: Parallel;
  /** The agents on this computer; `harnessChoices` says which of them the session can change to. */
  agents: readonly Agent[];
  /** The command line of the session's agent. */
  agent: readonly string[];
  config: readonly ConfigOption[];
  /** Codex runs on the account's ChatGPT connection, which has no speed options. */
  chatgpt?: boolean;
  onAgent: (command: string) => void;
  /** A choice of one of the agent's pickers. The composer asks before it allows full access. */
  onOption: (option: ConfigOption, value: string) => void;
};

const AGENT: Agent = { name: "Agent", command: ["agent", "serve"] };
const programOf = (command: readonly string[]) =>
  command[0]
    ?.split(/[\\/]/u)
    .at(-1)
    ?.replace(/\.exe$/iu, "");

/**
 * What the agent picker offers. Every thread runs on Agent, whose model list also has Antigravity's models, run by
 * Google's own CLI, so there is nothing to pick. A thread another agent began keeps it, and can move to Agent.
 */
export function harnessChoices(agents: readonly Agent[], agent: readonly string[]): readonly Agent[] {
  const program = programOf(agent);
  if (!program || program === "agent") return [];
  const command = agent.join(" ");
  const own = agents.find((choice) => choice.command.join(" ") === command) ?? { name: program, command: agent };
  return [own, AGENT];
}

const choiceLabel = (choice: ConfigOption["choices"][number]) => choice.name || choice.value;

/** The choice after the current one, around the end: what a picker's key steps to. Null for a picker with one choice. */
export function nextChoice(option: Pick<ConfigOption, "choices" | "current">) {
  if (option.choices.length < 2) return null;
  const at = option.choices.findIndex((choice) => choice.value === option.current);
  return option.choices[(at + 1) % option.choices.length] ?? null;
}

/** Follows the provider's catalog in either direction, including wraparound. */
export function effortChoice(option: Pick<ConfigOption, "current" | "choices">, direction: 1 | -1) {
  return nextChoice(direction > 0 ? option : { ...option, choices: [...option.choices].reverse() });
}

export function openEffort(root: HTMLElement) {
  const button = root.querySelector<HTMLButtonElement>(".composer-effort-trigger, [data-composer-compact-controls]");
  if (!button || button.disabled || button.closest("[inert]")) return;
  const opening = button.getAttribute("aria-expanded") !== "true";
  button.focus({ preventScroll: true });
  button.click();
  if (!opening || !button.hasAttribute("data-composer-compact-controls")) return;
  // A folded composer shares a menu with the other pickers. Start at its current effort.
  requestAnimationFrame(() => {
    const menu = document.getElementById(button.getAttribute("aria-controls") ?? "");
    const row =
      menu?.querySelector<HTMLElement>('[data-effort-choice][aria-checked="true"]') ??
      menu?.querySelector<HTMLElement>("[data-effort-choice]");
    row?.focus();
  });
}

type Models = ReturnType<typeof useModelPreferences>;
/** Picks a model and its effort together. */
type PickEffort = (option: ConfigOption, model: string, effort: string) => void;
type Controls = Props & { models: Models; bars: boolean; onEffort: PickEffort };

const effortOf = (config: readonly ConfigOption[]) => config.find((option) => option.category === "thought_level");

/**
 * The effort still to set once the agent has changed to `wanted.model`: null while it has not, or when the model does
 * not offer that effort or already runs at it. Agents list the efforts of the current model only.
 */
export function effortToApply(config: readonly ConfigOption[], wanted: { model: string; effort: string }) {
  if (config.find((option) => option.category === "model")?.current !== wanted.model) return null;
  const option = effortOf(config);
  if (!option || option.current === wanted.effort) return null;
  return option.choices.some((choice) => choice.value === wanted.effort) ? option : null;
}

export function ComposerControls(props: Props) {
  const { agent, agents, config } = props;
  const program = programOf(agent);
  const provider =
    agents.find((a) => a.command.length === agent.length && a.command.every((part, i) => part === agent[i]))?.name ??
    (!program || program === "agent" ? "Agent" : program);
  const models = useModelPreferences(
    provider,
    config.some((option) => option.category === "model"),
  );
  const bars = useDevicePreferences().effortDisplay === "bars";
  const wanted = useRef<{ model: string; effort: string } | null>(null);
  useEffect(() => {
    const next = wanted.current;
    if (!next || config.find((option) => option.category === "model")?.current !== next.model) return;
    wanted.current = null;
    const option = effortToApply(config, next);
    if (option) props.onOption(option, next.effort);
  });
  const onOption: Props["onOption"] = (option, value) => {
    wanted.current = null;
    if (option.category === "model") recordModel(provider, value);
    props.onOption(option, value);
  };
  const onEffort: PickEffort = (option, model, effort) => {
    const levels = effortOf(config);
    if (option.current === model) {
      if (levels && levels.current !== effort) onOption(levels, effort);
      return;
    }
    onOption(option, model);
    wanted.current = { model, effort };
  };
  const onAgent: Props["onAgent"] = (command) => {
    wanted.current = null;
    props.onAgent(command);
  };
  const controls = { ...props, agents: harnessChoices(agents, agent), models, bars, onOption, onEffort, onAgent };
  return (
    <ParallelContext.Provider value={props.parallel ?? null}>
      {props.compact ? <CompactControls {...controls} /> : <WideControls {...controls} />}
    </ParallelContext.Provider>
  );
}

function EffortBars({ option, value }: { option: ConfigOption; value: string }) {
  const count = option.choices.length;
  const at = option.choices.findIndex((choice) => choice.value === value);
  if (at < 0) return null;
  const off = /^(off|none|disabled)$/iu;
  const first = off.test(option.choices[0]!.value) ? 1 : 0;
  const level = off.test(value)
    ? 0
    : Math.min(5, Math.max(1, Math.round(((at + 1 - first) * 5) / Math.max(1, count - first))));
  return (
    <span aria-hidden="true" data-effort-bars={value} className="inline-flex h-3 items-end gap-px">
      {[1, 2, 3, 4, 5].map((i) => (
        <span
          key={i}
          className="w-0.5 rounded-sm bg-current"
          style={{ height: 2 + i * 2, opacity: i <= level ? 1 : 0.22 }}
        />
      ))}
    </span>
  );
}

function ModelOptions({
  option,
  models,
  onOption,
  effort,
  onEffort,
  close,
  chatgpt,
}: {
  option: ConfigOption;
  models: Models;
  onOption: Props["onOption"];
  effort?: ConfigOption;
  onEffort: PickEffort;
  close: () => void;
  chatgpt?: boolean;
}) {
  const t = useTranslation();
  const parallel = useContext(ParallelContext);
  const { pref, starred, recent, save } = models;
  const rows = orderedModels(option, pref, starred);
  const star = (value: string) => {
    if (!save.isPending) save.mutate({ star: value });
  };
  const hide = (value: string) =>
    save.mutate({
      hidden: pref.hidden.includes(value) ? pref.hidden.filter((name) => name !== value) : [...pref.hidden, value],
    });
  const hidden = option.choices.filter(
    (choice) => pref.hidden.includes(choice.value) && choice.value !== option.current,
  );
  return (
    <MenuGroup>
      <MenuLabel>{option.name}</MenuLabel>
      {parallel?.enabled && (
        <p className="px-2 py-1 text-xs text-muted">{t("Shift-click models to run in separate worktrees.")}</p>
      )}
      {save.isError && (
        <p role="alert" className="px-2 text-xs text-danger">
          {String(save.error)}
        </p>
      )}
      <ModelBrowser rows={rows} current={option.current} starred={starred} recent={recent}>
        {(shown, used) => (
          <MenuRadioGroup value={option.current} onValueChange={(value: string) => onOption(option, value)}>
            {shown.map((choice, shownIndex) => {
              const index = rows.indexOf(choice);
              const { value } = choice;
              const name = choiceLabel(choice);
              const favorite = starred.has(value);
              const move = (delta: number) => {
                const destination = rows[index + delta];
                if (!destination || starred.has(destination.value) !== favorite) return;
                const order = rows.map((row) => row.value);
                order[index] = destination.value;
                order[index + delta] = value;
                save.mutate({ order: [...order, ...pref.order.filter((id) => !order.includes(id))] });
              };
              return (
                <Fragment key={value}>
                  {used > 0 && shownIndex === 0 && <MenuLabel>Recent</MenuLabel>}
                  {used > 0 && shownIndex === used && <MenuLabel>Favorites</MenuLabel>}
                  {option.id === "ade.fx.model" &&
                    choice.description &&
                    choice.description !== shown[shownIndex - 1]?.description && (
                      <MenuLabel>{choice.description}</MenuLabel>
                    )}
                  <div
                    data-model-picker-row=""
                    data-parallel-selected={parallel?.values.includes(value) || undefined}
                    onClickCapture={(event) => {
                      if (!(event.target instanceof Element) || !event.target.closest('[role="menuitemradio"]')) return;
                      if (event.shiftKey && parallel?.enabled) {
                        event.preventDefault();
                        event.stopPropagation();
                        parallel.toggle(option, value);
                      } else parallel?.clear();
                    }}
                    className="group/model flex items-center"
                    onKeyDownCapture={(event) => {
                      if (!matchesKeyboardEvent(event.nativeEvent, "Mod+D")) return;
                      event.preventDefault();
                      event.stopPropagation();
                      if (!event.repeat) star(value);
                    }}
                  >
                    <MenuRadioItem value={value} closeOnSelect className="min-w-0 flex-1 h-auto" aria-label={name}>
                      {parallel?.values.includes(value) && <Icon name="check" className="size-3.5 shrink-0" />}
                      <span className="flex min-w-0 flex-col">
                        <span className="truncate">{name}</span>
                        {choice.description && option.id !== "ade.fx.model" && (
                          <span className="truncate text-xs text-muted">{choice.description}</span>
                        )}
                        {pref.hidden.includes(value) && <span className="text-xs text-muted">Hidden · in use</span>}
                      </span>
                    </MenuRadioItem>
                    {effort && (
                      <EffortPick
                        effort={effort}
                        model={name}
                        current={value === option.current}
                        pick={(level) => {
                          parallel?.clear();
                          onEffort(option, value, level);
                          close();
                        }}
                      />
                    )}
                    <MenuItem
                      aria-label={(favorite ? "Unfavorite " : "Favorite ") + name}
                      title={favorite ? "Remove favorite" : "Add favorite"}
                      closeOnSelect={false}
                      onSelect={() => star(value)}
                      disabled={save.isPending}
                    >
                      <Icon name={favorite ? "star-fill" : "star"} className="size-4" />
                    </MenuItem>
                    <MenuSub>
                      <MenuSubTrigger aria-label={"Manage " + name}>
                        <Icon name="ellipsis" className="size-4" />
                      </MenuSubTrigger>
                      <MenuSubContent>
                        {[-1, 1].map((delta) => {
                          const next = rows[index + delta];
                          return (
                            <MenuItem
                              key={delta}
                              disabled={!next || starred.has(next.value) !== favorite || save.isPending}
                              onSelect={() => move(delta)}
                            >
                              {delta < 0 ? "Move up" : "Move down"}
                            </MenuItem>
                          );
                        })}
                        <MenuItem disabled={save.isPending} onSelect={() => hide(value)}>
                          {pref.hidden.includes(value) ? "Show model" : "Hide model"}
                        </MenuItem>
                      </MenuSubContent>
                    </MenuSub>
                  </div>
                </Fragment>
              );
            })}
          </MenuRadioGroup>
        )}
      </ModelBrowser>
      {hidden.length > 0 && (
        <MenuSub>
          <MenuSubTrigger>Hidden models</MenuSubTrigger>
          <MenuSubContent>
            {hidden.map((choice) => (
              <MenuItem key={choice.value} onSelect={() => hide(choice.value)}>
                Show {choiceLabel(choice)}
              </MenuItem>
            ))}
          </MenuSubContent>
        </MenuSub>
      )}
      {chatgpt && <ChatGptPlanItems />}
    </MenuGroup>
  );
}

/**
 * The effort levels on a model's row: one click picks both. For the pointer only, since the arrow keys would otherwise
 * stop at every level of every model; the effort picker beside the model has the same choices for the keyboard.
 */
function EffortPick({
  effort,
  model,
  current,
  pick,
}: {
  effort: ConfigOption;
  model: string;
  current: boolean;
  pick: (level: string) => void;
}) {
  const at = effort.choices.findIndex((choice) => choice.value === effort.current);
  return (
    <span
      data-model-effort=""
      className={"h-6 shrink-0 items-end gap-0.5 px-1 " + (current ? "flex" : "hidden group-hover/model:flex")}
    >
      {effort.choices.map((choice, index) => (
        <button
          key={choice.value}
          type="button"
          tabIndex={-1}
          aria-label={`Use ${model} with ${choiceLabel(choice)} effort`}
          title={choiceLabel(choice)}
          className="group/level flex h-full w-2 items-end"
          onClick={() => pick(choice.value)}
        >
          <span
            className="w-full rounded-sm bg-current opacity-25 group-hover/level:opacity-100 data-[on]:opacity-80"
            data-on={current && index <= at ? "" : undefined}
            style={{ height: `${Math.round(((index + 1) * 100) / effort.choices.length)}%` }}
          />
        </button>
      ))}
    </span>
  );
}

function ModelControl({
  option,
  models,
  onOption,
  effort,
  onEffort,
  chatgpt,
}: {
  option: ConfigOption;
  models: Models;
  onOption: Props["onOption"];
  effort?: ConfigOption;
  onEffort: PickEffort;
  chatgpt?: boolean;
}) {
  const { disabled, textareaRef } = usePromptInput("ModelControl");
  const choices = orderedModels(option, models.pref, models.starred);
  const current = choices.find((choice) => choice.value === option.current);
  const name = current ? choiceLabel(current) : option.current;
  const menu = useModelMenu(textareaRef, !disabled);
  return (
    <Menu {...menu}>
      <MenuTrigger
        aria-label={option.name + ": " + name}
        title={name}
        disabled={disabled}
        data-slot="prompt-input-select"
        className="flex h-7 min-w-0 items-center gap-1 rounded-full px-2 text-sm text-secondary hover:bg-surface-muted hover:text-foreground disabled:opacity-45"
      >
        {current && brandOf(modelProvider(current)) && (
          <ProviderMark provider={modelProvider(current)} className="size-3.5" />
        )}
        <span className="truncate">{name}</span>
      </MenuTrigger>
      <MenuContent
        side="top"
        align="start"
        finalFocus={() => textareaRef.current}
        className="min-w-64 max-w-[min(30rem,90vw)]"
      >
        <ModelOptions
          option={option}
          models={models}
          onOption={onOption}
          effort={effort}
          onEffort={onEffort}
          close={() => menu.onOpenChange(false)}
          chatgpt={chatgpt}
        />
      </MenuContent>
    </Menu>
  );
}

function WideControls({ agents, agent, config, chatgpt, onAgent, onOption, onEffort, models, bars }: Controls) {
  return (
    <>
      {agents.length > 0 && (
        <PromptInputSelect
          label="Agent"
          heading="Agent"
          options={agents.map((choice) => ({ value: choice.command.join(" "), label: choice.name }))}
          value={agent.join(" ")}
          onValueChange={onAgent}
        />
      )}
      {config.map((option) =>
        option.category === "model" ? (
          <ModelControl
            key={option.id}
            option={option}
            models={models}
            onOption={onOption}
            effort={effortOf(config)}
            onEffort={onEffort}
            chatgpt={chatgpt}
          />
        ) : (
          <PromptInputSelect
            className={
              option.category === "thought_level"
                ? bars && option.choices.some((c) => c.value === option.current)
                  ? "composer-effort-trigger [&>.truncate]:sr-only"
                  : "composer-effort-trigger"
                : undefined
            }
            key={option.id}
            icon={PICKER_ICONS[option.category]?.(option)}
            label={option.name}
            heading={option.name}
            shortcut={PICKER_SHORTCUTS[option.category]}
            options={option.choices.map((choice) => ({
              value: choice.value,
              icon:
                bars && option.category === "thought_level" ? (
                  <EffortBars option={option} value={choice.value} />
                ) : undefined,
              label: choiceLabel(choice),
              description: choice.description || undefined,
            }))}
            value={option.current}
            onValueChange={(value) => onOption(option, value)}
          />
        ),
      )}
    </>
  );
}

function CompactControls({ agents, agent, config, chatgpt, onAgent, onOption, onEffort, models, bars }: Controls) {
  const { disabled, textareaRef, announce } = usePromptInput("ComposerControls");
  // A picker's key steps it although its button is folded away. One registration per key: the first picker of a
  // category has it, as the first button would.
  const step = (category: string) => {
    const option = config.find((candidate) => candidate.category === category);
    const next =
      option &&
      nextChoice(
        category === "model" ? { ...option, choices: orderedModels(option, models.pref, models.starred) } : option,
      );
    if (!option || !next) return;
    onOption(option, next.value);
    announce(`${option.name}: ${choiceLabel(next)}`);
  };
  const steps = (category: string) => {
    const option = config.find((candidate) => candidate.category === category);
    return !disabled && !!option && option.choices.length > 1;
  };
  const menu = useModelMenu(textareaRef, !disabled && config.some((option) => option.category === "model"));
  useHotkey("Mod+Shift+A", () => step("mode"), { enabled: steps("mode"), conflictBehavior: "allow" });

  if (agents.length === 0 && config.length === 0) return null;
  const current = agent.join(" ");
  return (
    <Menu {...menu}>
      <MenuTrigger
        aria-label="More composer controls"
        title="More composer controls"
        disabled={disabled}
        data-composer-compact-controls=""
        className="flex size-7 shrink-0 items-center justify-center rounded-md text-secondary hover:bg-surface-muted hover:text-foreground disabled:opacity-45"
      >
        <Icon name="ellipsis" className="size-4" />
      </MenuTrigger>
      <MenuContent side="top" align="start" finalFocus={() => textareaRef.current}>
        {agents.length > 0 && (
          <MenuGroup>
            <MenuLabel>Agent</MenuLabel>
            <MenuRadioGroup value={current} onValueChange={(value: string) => onAgent(value)}>
              {agents.map((choice) => (
                <MenuRadioItem key={choice.command.join(" ")} value={choice.command.join(" ")} closeOnSelect>
                  {choice.name}
                </MenuRadioItem>
              ))}
            </MenuRadioGroup>
          </MenuGroup>
        )}
        {config.map((option, at) => (
          <Fragment key={option.id}>
            {(at > 0 || agents.length > 0) && <MenuSeparator />}
            {option.category === "model" ? (
              <ModelOptions
                option={option}
                models={models}
                onOption={onOption}
                effort={effortOf(config)}
                onEffort={onEffort}
                close={() => menu.onOpenChange(false)}
                chatgpt={chatgpt}
              />
            ) : (
              <MenuGroup>
                <MenuLabel>
                  {option.name}{" "}
                  {bars && option.category === "thought_level" && <EffortBars option={option} value={option.current} />}
                </MenuLabel>
                <MenuRadioGroup value={option.current} onValueChange={(value: string) => onOption(option, value)}>
                  {option.choices.map((choice) => (
                    <MenuRadioItem
                      data-effort-choice={option.category === "thought_level" ? "" : undefined}
                      key={choice.value}
                      value={choice.value}
                      closeOnSelect
                      className={choice.description ? "h-auto items-start py-1.5" : undefined}
                    >
                      {choice.description ? (
                        <span className="flex min-w-0 flex-col">
                          <span>{choiceLabel(choice)}</span>
                          <span className="text-xs text-muted">{choice.description}</span>
                        </span>
                      ) : (
                        choiceLabel(choice)
                      )}
                    </MenuRadioItem>
                  ))}
                </MenuRadioGroup>
              </MenuGroup>
            )}
          </Fragment>
        ))}
      </MenuContent>
    </Menu>
  );
}
