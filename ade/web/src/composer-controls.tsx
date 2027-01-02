// The composer's pickers, each a button with its menu: the agent, the model, the reasoning with what else the agent
// offers under it, and the permission mode. In a narrow composer all but the model are icons.
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuLabel,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuSub,
  MenuSubContent,
  MenuSubTrigger,
  MenuTrigger,
} from "@rokartur/ui/menu";
import { usePromptInput } from "@rokartur/ui/prompt-input";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useState, type ReactNode } from "react";
import { choiceLabel, effortLevel, modeIcon, sortedOptions } from "./composer-models";
import { Icon, SurfaceGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import type { ConfigOption } from "./ipc";
import { ModelPicker } from "./model-picker";
import { recordModel } from "./model-preferences";
import { ParallelContext, type Parallel } from "./parallel-models";
import { PickerButton } from "./picker-button";
import { useDevicePreferences } from "./settings-store";
import { Tip } from "./tooltip";

type Agent = { name: string; command: readonly string[] };

type Props = {
  session: string;
  /** Whether the pickers show as icons. */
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
  /** Opens the settings where a provider is added. */
  onProviders?: () => void;
};

const AGENT: Agent = { name: "Agent", command: ["agent", "serve"] };
const programOf = (command: readonly string[]) =>
  command[0]
    ?.split(/[\\/]/u)
    .at(-1)
    ?.replace(/\.exe$/iu, "");

/** The name of the agent that runs `command`. Copilot's threads from before its own server still run over ACP. */
function nameOf(agents: readonly Agent[], command: readonly string[]) {
  const line = command.join(" ");
  const same = line === "copilot --acp" ? (choice: Agent) => choice.command[0] === "copilot" : undefined;
  return agents.find(same ?? ((choice) => choice.command.join(" ") === line))?.name;
}

/**
 * What the agent picker offers. Every thread runs on Agent, whose model list also has Antigravity's models, run by
 * Google's own CLI, so there is nothing to pick. A thread another agent began keeps it, and can move to Agent.
 */
export function harnessChoices(agents: readonly Agent[], agent: readonly string[]): readonly Agent[] {
  const program = programOf(agent);
  if (!program || program === "agent") return [];
  return [{ name: nameOf(agents, agent) ?? program, command: agent }, AGENT];
}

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

/** Opens the reasoning levels, with the keyboard on the one in use, or closes them. */
export function openEffort(root: HTMLElement) {
  const button = root.querySelector<HTMLButtonElement>("[data-effort-picker]");
  if (!button || button.disabled || button.closest("[inert]")) return;
  const opening = button.getAttribute("aria-expanded") !== "true";
  button.click();
  if (!opening) return;
  requestAnimationFrame(() => {
    document.querySelector<HTMLElement>('[data-effort-menu] [role="menuitemradio"][aria-checked="true"]')?.focus();
  });
}

export function ComposerControls({ session, compact, parallel, agents, agent, config, chatgpt, ...on }: Props) {
  const { disabled, announce } = usePromptInput("ComposerControls");
  const program = programOf(agent);
  const builtIn = !program || program === "agent";
  const provider = nameOf(agents, agent) ?? (builtIn ? "Agent" : program);
  const { model, effort, mode, speed, others } = sortedOptions(config);
  const pick: Props["onOption"] = (option, value) => {
    if (option.category === "model") recordModel(provider, value);
    on.onOption(option, value);
  };
  useHotkey(
    "Mod+Shift+A",
    () => {
      const next = mode && nextChoice(mode);
      if (!next) return;
      pick(mode, next.value);
      announce(`${mode.name}: ${choiceLabel(next)}`);
    },
    { enabled: !disabled && !!mode && mode.choices.length > 1, conflictBehavior: "allow" },
  );
  const harnesses = harnessChoices(agents, agent);
  const select = { compact, onOption: pick, model: model && choiceLabel(currentOf(model)) };
  return (
    <ParallelContext.Provider value={parallel ?? null}>
      {harnesses.length > 0 && (
        <AgentPicker agents={harnesses} current={agent.join(" ")} compact={compact} onAgent={on.onAgent} />
      )}
      {model && (
        <ModelPicker
          session={session}
          builtIn={builtIn}
          provider={provider}
          option={model}
          speed={speed}
          chatgpt={chatgpt}
          onOption={pick}
          onProviders={on.onProviders}
        />
      )}
      {effort && <OptionPicker {...select} option={effort} under={others} />}
      {mode && <OptionPicker {...select} option={mode} />}
      {!effort && others.map((option) => <OptionPicker key={option.id} {...select} option={option} />)}
    </ParallelContext.Provider>
  );
}

const currentOf = ({ choices, current }: ConfigOption) =>
  choices.find((choice) => choice.value === current) ?? { name: current, value: current };

/** A picker's button with its tooltip, and the menu over it. */
function PickerMenu({
  title,
  name,
  icon,
  label,
  value,
  command,
  keys,
  children,
  ...content
}: {
  title: string;
  /** What the agent calls it. */
  name: string;
  icon?: ReactNode;
  /** Without one the icon stands alone, and the tooltip tells the value. */
  label?: string;
  value: string;
  command?: "ade::PickEffort";
  keys?: string;
  className: string;
  children: ReactNode;
}) {
  const { disabled, textareaRef } = usePromptInput("PickerMenu");
  const [open, setOpen] = useState(false);
  const effort = command ? "" : undefined;
  return (
    // Modal by default: the press that closes it would not reach the next picker.
    <Menu open={open} onOpenChange={setOpen} modal={false}>
      <Tip label={label ? title : `${title}: ${value}`} command={command} keys={keys} off={open}>
        <MenuTrigger
          disabled={disabled}
          data-effort-picker={effort}
          render={<PickerButton name={`${name}: ${value}`} icon={icon} label={label} />}
        />
      </Tip>
      <MenuContent
        side="top"
        align="start"
        sideOffset={8}
        finalFocus={() => textareaRef.current}
        data-effort-menu={effort}
        {...content}
      >
        {children}
      </MenuContent>
    </Menu>
  );
}

function AgentPicker({
  agents,
  current,
  compact,
  onAgent,
}: {
  agents: readonly Agent[];
  current: string;
  compact: boolean;
  onAgent: Props["onAgent"];
}) {
  const t = useTranslation();
  const name = agents.find((choice) => choice.command.join(" ") === current)?.name ?? "";
  return (
    <PickerMenu
      title={t("Agent")}
      name={t("Agent")}
      value={name}
      label={compact ? undefined : name}
      icon={compact && <SurfaceGlyph name="bot" className="size-3.5" />}
      className="min-w-48"
    >
      <MenuGroup>
        <MenuLabel>{t("Agent")}</MenuLabel>
        <MenuRadioGroup value={current} onValueChange={(value: string) => value !== current && onAgent(value)}>
          {agents.map((choice) => (
            <MenuRadioItem key={choice.command.join(" ")} value={choice.command.join(" ")} closeOnSelect>
              {choice.name}
            </MenuRadioItem>
          ))}
        </MenuRadioGroup>
      </MenuGroup>
    </PickerMenu>
  );
}

function OptionPicker({
  option,
  under = [],
  compact,
  model,
  onOption,
}: {
  option: ConfigOption;
  /** The pickers that stand under this one's choices. */
  under?: readonly ConfigOption[];
  compact: boolean;
  /** The model in use, which the levels of reasoning are of. */
  model?: string;
  onOption: Props["onOption"];
}) {
  const t = useTranslation();
  const effort = option.category === "thought_level";
  const mode = option.category === "mode";
  const bars = useDevicePreferences().effortDisplay === "bars" && effort;
  const drawn = bars && effortLevel(option.choices, option.current) !== null;
  const value = option.choices.some((choice) => choice.value === option.current)
    ? choiceLabel(currentOf(option))
    : t(option.name);
  const title = effort ? t("Reasoning") : t(option.name);
  let icon: ReactNode;
  if (drawn) icon = <EffortBars option={option} value={option.current} />;
  else if (effort) icon = <SurfaceGlyph name="gauge" className="size-3.5" />;
  else if (mode) icon = <Icon name={modeIcon(option.current)} className="size-3.5" />;
  else if (compact) icon = <Icon name="settings-2" className="size-3.5" />;
  return (
    <PickerMenu
      title={title}
      name={t(option.name)}
      value={value}
      icon={icon}
      label={drawn || compact ? undefined : value}
      command={effort ? "ade::PickEffort" : undefined}
      keys={mode ? "secondary-shift-a" : undefined}
      className="max-w-80 min-w-52"
    >
      <MenuGroup>
        {effort ? (
          <MenuLabel className="mx-2 mb-1 flex h-[33px] items-center gap-4 border-b border-border/70 p-0">
            {title}
            {model && <span className="ml-auto min-w-0 truncate">{model}</span>}
          </MenuLabel>
        ) : (
          <MenuLabel>{title}</MenuLabel>
        )}
        <Choices option={option} bars={bars} onOption={onOption} />
      </MenuGroup>
      {under.length > 0 && <MenuSeparator />}
      {under.map((other) => (
        <MenuSub key={other.id}>
          <MenuSubTrigger className="h-auto py-1">
            <span className="flex min-w-0 flex-col">
              <span className="truncate text-xs text-muted">{t(other.name)}</span>
              <span className="truncate">{choiceLabel(currentOf(other))}</span>
            </span>
          </MenuSubTrigger>
          <MenuSubContent className="max-w-72">
            <Choices option={other} onOption={onOption} />
          </MenuSubContent>
        </MenuSub>
      ))}
    </PickerMenu>
  );
}

function Choices({ option, bars, onOption }: { option: ConfigOption; bars?: boolean; onOption: Props["onOption"] }) {
  const t = useTranslation();
  return (
    <MenuRadioGroup value={option.current} onValueChange={(value: string) => onOption(option, value)}>
      {option.choices.map((choice) => {
        const isDefault = choice.description === "Default";
        const description = isDefault ? "" : choice.description;
        return (
          <MenuRadioItem
            key={choice.value}
            value={choice.value}
            closeOnSelect
            className={description ? "h-auto py-1.5" : undefined}
          >
            {bars && <EffortBars option={option} value={choice.value} />}
            {option.category === "mode" && <Icon name={modeIcon(choice.value)} className="size-3.5" />}
            <span className="flex min-w-0 flex-col">
              <span className="truncate">{choiceLabel(choice)}</span>
              {description && <span className="truncate text-xs text-muted">{t(description)}</span>}
            </span>
            {isDefault && choice.value !== option.current && (
              <span className="-mr-5 ml-auto shrink-0 text-xs text-muted">{t("Default")}</span>
            )}
          </MenuRadioItem>
        );
      })}
    </MenuRadioGroup>
  );
}

function EffortBars({ option, value }: { option: ConfigOption; value: string }) {
  const level = effortLevel(option.choices, value);
  if (level === null) return null;
  return (
    <span aria-hidden="true" data-effort-bars={value} className="inline-flex h-3 shrink-0 items-end gap-px">
      {[1, 2, 3, 4, 5].map((i) => (
        <span
          key={i}
          className="w-0.5 rounded-[1px] bg-current"
          style={{ height: 2 + i * 2, opacity: i <= level ? 1 : 0.22 }}
        />
      ))}
    </span>
  );
}
