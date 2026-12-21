// The composer's pickers: the agent, and the agent's own (model, effort, permission mode and what else it offers). A
// wide composer shows each as a button with its menu. A narrow one folds them into one menu, after T3 Code's
// `CompactComposerControlsMenu.tsx` at 3f4e5a2, and the keys that step a picker go on working there.
import {
  Menu,
  MenuContent,
  MenuGroup,
  MenuLabel,
  MenuRadioGroup,
  MenuRadioItem,
  MenuSeparator,
  MenuTrigger,
} from "@rokartur/ui/menu";
import { PromptInputSelect, usePromptInput } from "@rokartur/ui/prompt-input";
import { useHotkey } from "@tanstack/react-hotkeys";
import { Fragment } from "react";
import { Icon } from "./icon";
import type { ConfigOption } from "./ipc";

/** The keys that step a picker to its next choice, as in the gpui ADE. */
export const PICKER_SHORTCUTS: Record<string, string> = {
  model: "mod+shift+m",
  thought_level: "mod+shift+e",
  mode: "mod+shift+a",
};

type Agent = { name: string; command: readonly string[] };

type Props = {
  /** Whether the pickers fold into one menu. */
  compact: boolean;
  /** The agents the session can change to; none hides that picker. */
  agents: readonly Agent[];
  /** The command line of the session's agent. */
  agent: readonly string[];
  config: readonly ConfigOption[];
  onAgent: (command: string) => void;
  /** A choice of one of the agent's pickers. The composer asks before it allows full access. */
  onOption: (option: ConfigOption, value: string) => void;
};

const choiceLabel = (choice: ConfigOption["choices"][number]) => choice.name || choice.value;

/** The choice after the current one, around the end: what a picker's key steps to. Null for a picker with one choice. */
export function nextChoice(option: Pick<ConfigOption, "choices" | "current">) {
  if (option.choices.length < 2) return null;
  const at = option.choices.findIndex((choice) => choice.value === option.current);
  return option.choices[(at + 1) % option.choices.length] ?? null;
}

export function ComposerControls(props: Props) {
  return props.compact ? <CompactControls {...props} /> : <WideControls {...props} />;
}

function WideControls({ agents, agent, config, onAgent, onOption }: Props) {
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
      {config.map((option) => (
        <PromptInputSelect
          key={option.id}
          label={option.name}
          heading={option.name}
          shortcut={PICKER_SHORTCUTS[option.category]}
          options={option.choices.map((choice) => ({
            value: choice.value,
            label: choiceLabel(choice),
            description: choice.description || undefined,
          }))}
          value={option.current}
          onValueChange={(value) => onOption(option, value)}
        />
      ))}
    </>
  );
}

function CompactControls({ agents, agent, config, onAgent, onOption }: Props) {
  const { disabled, textareaRef, announce } = usePromptInput("ComposerControls");
  // A picker's key steps it although its button is folded away. One registration per key: the first picker of a
  // category has it, as the first button would.
  const step = (category: string) => {
    const option = config.find((candidate) => candidate.category === category);
    const next = option && nextChoice(option);
    if (!option || !next) return;
    onOption(option, next.value);
    announce(`${option.name}: ${choiceLabel(next)}`);
  };
  const steps = (category: string) => {
    const option = config.find((candidate) => candidate.category === category);
    return !disabled && !!option && option.choices.length > 1;
  };
  useHotkey("Mod+Shift+M", () => step("model"), { enabled: steps("model"), conflictBehavior: "allow" });
  useHotkey("Mod+Shift+E", () => step("thought_level"), {
    enabled: steps("thought_level"),
    conflictBehavior: "allow",
  });
  useHotkey("Mod+Shift+A", () => step("mode"), { enabled: steps("mode"), conflictBehavior: "allow" });

  if (agents.length === 0 && config.length === 0) return null;
  const current = agent.join(" ");
  return (
    <Menu>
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
            <MenuGroup>
              <MenuLabel>{option.name}</MenuLabel>
              <MenuRadioGroup value={option.current} onValueChange={(value: string) => onOption(option, value)}>
                {option.choices.map((choice) => (
                  <MenuRadioItem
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
          </Fragment>
        ))}
      </MenuContent>
    </Menu>
  );
}
