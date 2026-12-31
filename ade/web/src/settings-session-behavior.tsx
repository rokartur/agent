import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { SelectControl, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";
import { Switch } from "@rokartur/ui/switch";
import { useState, type ReactNode } from "react";
import type { ProviderRouting, RoutingEdit } from "./bindings";
import { msg, useTranslation } from "./internationalization";
import { SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";

type Save = (change: RoutingEdit) => Promise<boolean>;
type Props = {
  area: "appearance" | "general" | "chat" | "labs" | "tools";
  data: ProviderRouting;
  disabled: boolean;
  save: Save;
};
type Behavior = ProviderRouting["behavior"];
type ToggleKey = { [K in keyof Behavior]: Behavior[K] extends boolean ? K : never }[keyof Behavior];

function Limit({
  name,
  field,
  description,
  value,
  disabled,
  save,
}: {
  name: string;
  field: "reserve_tokens" | "web_search_max_uses";
  description: string;
  value: string;
  disabled: boolean;
  save: Save;
}) {
  const t = useTranslation();
  const [draft, setDraft] = useState(value);
  const number = draft.trim();
  const valid =
    (field === "web_search_max_uses" && !number) ||
    (/^\d+$/.test(number) &&
      BigInt(number) >= (field === "reserve_tokens" ? 4096n : 1n) &&
      BigInt(number) <= 18446744073709551615n);
  const changed = number !== value;
  return (
    <SettingsRow title={name} description={description}>
      <form
        className="flex items-center gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          if (changed && valid && !disabled) void save({ type: "behavior", key: field, value: number });
        }}
      >
        <Input
          label={name}
          hideLabel
          className="min-w-0 flex-1"
          value={draft}
          inputMode="numeric"
          maxLength={20}
          disabled={disabled}
          placeholder={field === "web_search_max_uses" ? t("Provider default") : undefined}
          aria-invalid={!valid}
          onChange={(event) => setDraft(event.currentTarget.value)}
        />
        <Button
          type="submit"
          variant="secondary"
          size="sm"
          disabled={disabled || !changed || !valid}
          aria-label={t("Save {setting}", { setting: name })}
        >
          {t("Save")}
        </Button>
      </form>
    </SettingsRow>
  );
}

function Patterns({
  name,
  field,
  patterns,
  disabled,
  save,
}: {
  name: string;
  field: "instruction_excludes" | "claudeMdExcludes";
  patterns: string[];
  disabled: boolean;
  save: Save;
}) {
  const t = useTranslation();
  const [draft, setDraft] = useState("");
  const add = async () => {
    if (
      !disabled &&
      draft.trim() &&
      (await save({ type: "exclusion", key: field, pattern: draft.trim(), remove: false }))
    )
      setDraft("");
  };
  return (
    <SettingsRow
      title={name}
      description={t("Add one absolute or project-relative glob at a time. Imports are included.")}
    >
      <form
        className="flex items-center gap-2"
        onSubmit={(event) => {
          event.preventDefault();
          void add();
        }}
      >
        <Input
          label={name}
          hideLabel
          disabled={disabled}
          placeholder="docs/**"
          className="min-w-0 flex-1"
          value={draft}
          onChange={(event) => setDraft(event.currentTarget.value)}
        />
        <Button
          size="sm"
          type="submit"
          variant="secondary"
          disabled={disabled || !draft.trim() || patterns.includes(draft.trim())}
          aria-label={t("Add to {list}", { list: name })}
        >
          {t("Add")}
        </Button>
      </form>
      {patterns.map((pattern, i) => (
        <div key={i + "-" + pattern} className="flex items-center justify-between gap-2">
          <code className="break-all">{pattern}</code>
          <Button
            size="sm"
            variant="ghost"
            disabled={disabled}
            aria-label={t("Remove {pattern} from {list}", { pattern, list: name })}
            onClick={() => void save({ type: "exclusion", key: field, pattern, remove: true })}
          >
            {t("Remove")}
          </Button>
        </div>
      ))}
    </SettingsRow>
  );
}

export function SessionBehavior({ area, data, disabled, save }: Props) {
  const t = useTranslation();
  const values = data.behavior;
  if (!values) return null;
  const blocked = (field: string) => disabled || data.locked.includes(field);
  const apply = (key: string, value: string) => void save({ type: "behavior", key, value });
  const section = (id: string, title: string, rows: ReactNode) => (
    <SettingsSection id={id} title={title} description={t("Applies to new Agent sessions on this device.")}>
      <SettingsGroup>{rows}</SettingsGroup>
    </SettingsSection>
  );
  const toggle = (field: ToggleKey, title: string, description: string, unavailable = false) => (
    <SettingsRow
      title={title}
      description={description}
      control={
        <Switch
          aria-label={title}
          disabled={unavailable || blocked(field)}
          checked={!unavailable && values[field]}
          onCheckedChange={(v) => apply(field, String(v))}
        />
      }
    />
  );
  const choice = (
    field:
      | "shell"
      | "theme"
      | "working_animation"
      | "syntax_theme"
      | "group_tools"
      | "menu_rows"
      | "ponytail"
      | "caveman"
      | "output_style"
      | "context_source"
      | "editor_mode",
    title: string,
    description: string,
    options: string[],
    translate = true,
  ) => (
    <SettingsRow
      title={title}
      description={description}
      control={
        <SelectRoot
          label={title}
          options={options.map((value) => ({ value, label: translate ? t(value) : value }))}
          value={values[field]}
          onValueChange={(v) => apply(field, v)}
        >
          <SelectLabel className="sr-only" />
          <SelectControl disabled={blocked(field)}>
            <SelectTrigger />
            <SelectPopup />
          </SelectControl>
        </SelectRoot>
      }
    />
  );
  const limit = (field: "reserve_tokens" | "web_search_max_uses", name: string, description: string) => (
    <Limit
      key={field + values[field]}
      name={name}
      description={description}
      field={field}
      value={values[field]}
      disabled={blocked(field)}
      save={save}
    />
  );
  switch (area) {
    case "appearance":
      return section(
        "agent-terminal-display",
        t("Agent CLI terminal"),
        <>
          {choice(
            "theme",
            t("Terminal palette"),
            t(
              "Auto follows the terminal background. Daltonized palettes use blue and orange. NO_COLOR disables colors.",
            ),
            values.themes,
            false,
          )}
          {choice(
            "syntax_theme",
            t("Terminal code colors"),
            t("Auto adapts OneHalfDark to the terminal palette. Named themes keep their own colors."),
            values.syntax_themes,
            false,
          )}
          {choice(
            "working_animation",
            t("Activity symbol"),
            t("Shown while working and beside the completed turn."),
            values.animations,
            false,
          )}
          {choice(
            "menu_rows",
            t("Visible slash commands"),
            t("Scroll to see the rest of the menu."),
            [...new Set(["4", "6", "8", "10", "12", values.menu_rows])],
            false,
          )}
          {choice(
            "group_tools",
            t("Group completed tools"),
            t("Group consecutive calls (run) or all calls before the answer (turn). Press Ctrl+O for details."),
            ["run", "turn"],
            false,
          )}
          {toggle(
            "footer_cost",
            t("Session cost in the corner"),
            t("Use the OpenRouter charge or estimate the cost at catalog prices."),
          )}
          {toggle("footer_account", t("Account beside the model"), t("Show the name of the active account."))}
        </>,
      );
    case "general":
      return (
        <>
          {section(
            "agent-terminal-alerts",
            t("Agent CLI activity"),
            <>
              {toggle(
                "notifications",
                t("Terminal notifications"),
                t(
                  "Notify when a background terminal finishes a turn, requests approval or receives a PushNotification.",
                ),
              )}
              {toggle(
                "progress_bar",
                t("Terminal progress indicator"),
                t("Report activity to terminals that support OSC 9;4."),
              )}
            </>,
          )}
          {section(
            "agent-shell",
            t("Shell environment"),
            <>
              {values.windows
                ? choice(
                    "shell",
                    t("Windows command shell"),
                    t(
                      "Auto tries Git Bash, PowerShell 7 and Windows PowerShell 5.1 in order. Restart the CLI to change the shell for tools and ! commands.",
                    ),
                    ["auto", "bash", "pwsh", "powershell", "cmd"],
                    false,
                  )
                : toggle(
                    "shell_snapshot",
                    t("Load login shell environment"),
                    t("On Unix, use the login shell environment for Bash and ! at startup and after /reload."),
                  )}
              {toggle(
                "blood",
                t("Blood command-line tools"),
                t(
                  "Use Blood's bgrep, bfd, bdu, bjq and bawk for rg, fd, du, jq and awk. Turn it off for ripgrep and the other standard versions.",
                ),
              )}
            </>,
          )}
        </>
      );
    case "labs":
      return section(
        "agent-rtk",
        t("Command output"),
        toggle(
          "rtk",
          t("Reduce Bash output with rtk"),
          t("Requires rtk on this device. Use /rtk to see token savings."),
        ),
      );
    case "chat":
      return (
        <>
          {section(
            "agent-compaction",
            t("Context management"),
            <>
              {toggle(
                "auto_compact",
                t("Automatic compaction"),
                t("Summarize near the context limit or after an idle hour above 100,000 tokens."),
              )}
              {toggle(
                "precompute_compaction",
                t("Prepare summaries in advance"),
                t("Requires automatic compaction. Background summaries cost tokens even when unused."),
                !values.auto_compact,
              )}
              {limit("reserve_tokens", t("Reserved tokens"), t("Keep at least 4096 tokens available for the reply."))}
              {toggle(
                "condense",
                t("Condense old tool results"),
                t("Replace older results with notes. The agent can call the tool again."),
              )}
            </>,
          )}
          {section(
            "agent-editor",
            t("Message editing"),
            choice(
              "editor_mode",
              t("Editing keys"),
              t(
                "Vim keys in the message field of Agent CLI conversations and in the terminal. /vim switches them too.",
              ),
              [msg("normal"), "vim"],
            ),
          )}
          {section(
            "agent-style",
            t("Response style"),
            <>
              {choice("ponytail", t("Ponytail"), t("Keep answers brief and avoid unnecessary work."), [
                msg("off"),
                msg("lite"),
                msg("full"),
                msg("ultra"),
              ])}
              {choice(
                "caveman",
                t("Caveman"),
                t("Use caveman, ultracave or megacave instructions for shorter replies."),
                [msg("off"), msg("full"), msg("ultra"), msg("wenyan")],
              )}
              {choice(
                "output_style",
                t("Output style"),
                t("Include a built-in Claude Code style in the system prompt."),
                [msg("default"), msg("Proactive"), msg("Concise"), msg("Explanatory"), msg("Learning")],
              )}
            </>,
          )}
        </>
      );
    case "tools":
      return (
        <>
          {section(
            "agent-search",
            t("Web search"),
            limit(
              "web_search_max_uses",
              t("Searches per request"),
              t("Limit paid Anthropic searches to a positive whole number. Leave empty for the provider default."),
            ),
          )}
          {section(
            "agent-memory",
            t("Instructions and memory"),
            <>
              {choice(
                "context_source",
                t("Context source"),
                t("Load skills, instructions and memory from the selected directories."),
                [msg("both"), ".agents", ".claude"],
              )}
              {toggle(
                "memory_mode",
                t("Memory mode"),
                t("Read MEMORY.md indexes and update global and project notes. Use /memory to check loaded files."),
              )}
              <Patterns
                name={t("Instruction exclusions")}
                field="instruction_excludes"
                patterns={values.instruction_excludes}
                disabled={blocked("instruction_excludes")}
                save={save}
              />
              <Patterns
                name={t("CLAUDE.md exclusions")}
                field="claudeMdExcludes"
                patterns={values.claude_md_excludes}
                disabled={blocked("claudeMdExcludes")}
                save={save}
              />
              {values.hidden_exclusions && (
                <p role="status">{t("Some patterns are hidden. Edit them in settings.json.")}</p>
              )}
            </>,
          )}
        </>
      );
  }
}
