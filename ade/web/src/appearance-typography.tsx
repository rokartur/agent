// Appearance → Typography: a family and a size for each kind of text, with a sample under it. The rows, their text and
// the samples are T3 Code's, apps/web/src/components/settings/TypographySettings.tsx and SettingsFontPreviews.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { parseAnsi, useHighlightedLines } from "@rokartur/ui/code-viewer";
import { Input } from "@rokartur/ui/input";
import { Fragment, useEffect, useId, useMemo, useRef, useState, type ReactNode } from "react";
import {
  DEFAULT_CODE_STACK,
  DEFAULT_SANS_STACK,
  DEFAULT_SETTINGS,
  LIMITS,
  needsSeparateFonts,
  ROWS,
  sanitizeFontFamilies,
  type Settings,
} from "./appearance-model";
import type { AppearanceStore } from "./appearance-store";
import { ChoiceSelect } from "./choice-select";
import { DiffStat } from "./diff-stat";
import { FileGlyph } from "./file-glyph";
import { useTranslation } from "./internationalization";
import { AdvancedSettings, SettingResetButton, SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";
import { SwitchRow } from "./settings-rows";
import { WordWrapRow } from "./settings-transcript";
import { Span } from "./shell-command-block";

const SANS = ["Inter", "SF Pro Text", "Segoe UI", "Roboto", "Helvetica Neue", "Arial", "Noto Sans", "Georgia"];
const MONO = [
  "JetBrains Mono",
  "Fira Code",
  "SF Mono",
  "Menlo",
  "Consolas",
  "Cascadia Code",
  "Source Code Pro",
  "IBM Plex Mono",
  "Hack",
];

type FamilyKey = "fontFamilySans" | "fontFamilyComposer" | "fontFamilyCode" | "fontFamilyTerminal";
type SizeKey = "fontSizeInterface" | "fontSizePrompt" | "fontSizeCode" | "fontSizeTerminal";

export function Typography({
  shown,
  store,
  mac,
  target,
  threads,
}: {
  shown: Settings;
  store: AppearanceStore;
  mac: boolean;
  target: string;
  threads: boolean;
}) {
  const t = useTranslation();
  // The composer's and the terminal's rows are asked for by name too: they are drawn at once, and the setting they
  // need is turned on and saved, since the terminal reads it and a font set without it would change nothing.
  const asked = needsSeparateFonts(target);
  const separate = shown.separateFonts || asked;
  useEffect(() => {
    if (asked && !store.getState().settings.separateFonts) store.update({ separateFonts: true });
  }, [asked, store]);
  const row = { shown, store };
  const sans = defaultFamily(DEFAULT_SANS_STACK, mac) ?? t("System default");
  const mono = defaultFamily(DEFAULT_CODE_STACK, mac) ?? t("System monospace");
  // index.css asks for `ui-monospace` first, which WebKit draws as SF Mono; the terminal has no such name to ask for.
  const code = mac ? "SF Mono" : mono;
  return (
    <SettingsSection id="typography" title={t("Typography")}>
      <SettingsGroup>
        <FontRow
          {...row}
          id={ROWS.interfaceFont}
          title={t("Interface font")}
          description={t("Everything outside code blocks and the terminal.")}
          resetLabel={t("Reset interface font to default")}
          family="fontFamilySans"
          size="fontSizeInterface"
          fallback={sans}
          suggestions={SANS}
        >
          {!separate && <PromptSample />}
        </FontRow>
        {separate && (
          <FontRow
            {...row}
            id={ROWS.promptFont}
            title={t("Prompt font")}
            description={t("Only the box you write prompts in. Mono works well here.")}
            resetLabel={t("Reset prompt font to default")}
            family="fontFamilyComposer"
            size="fontSizePrompt"
            fallback={shown.fontFamilySans ? unquoted(shown.fontFamilySans) : sans}
            suggestions={[...SANS, ...MONO]}
          >
            <PromptSample />
          </FontRow>
        )}
        <FontRow
          {...row}
          id={ROWS.codeFont}
          title={separate ? t("Code font") : t("Monospace font")}
          description={
            separate
              ? t("Code blocks, diffs, and file previews.")
              : t("Code blocks, diffs, file previews, and the terminal.")
          }
          resetLabel={separate ? t("Reset code font to default") : t("Reset monospace font to default")}
          family="fontFamilyCode"
          size="fontSizeCode"
          fallback={code}
          suggestions={MONO}
        >
          <CodeSample />
          {!separate && <TerminalSample />}
        </FontRow>
        {separate && (
          <FontRow
            {...row}
            id={ROWS.terminalFont}
            title={t("Terminal font")}
            description={t("Terminal output, independent from code blocks and diffs.")}
            resetLabel={t("Reset terminal font to default")}
            family="fontFamilyTerminal"
            size="fontSizeTerminal"
            fallback={mono}
            suggestions={MONO}
          >
            <TerminalSample />
          </FontRow>
        )}
        {threads && <WordWrapRow />}
        <AdvancedSettings targetIds={[ROWS.separateFonts, ROWS.fontSmoothing]}>
          <SwitchRow
            id={ROWS.separateFonts}
            title={t("Separate fonts")}
            description={t("Set the prompt, code, and terminal fonts separately instead of one monospace font.")}
            checked={separate}
            onChange={(separateFonts) => store.update({ separateFonts })}
          />
          {mac && (
            <SwitchRow
              id={ROWS.fontSmoothing}
              title={t("Font smoothing")}
              description={t("Use thinner grayscale text smoothing instead of the macOS default.")}
              checked={shown.fontSmoothing}
              onChange={(fontSmoothing) => store.update({ fontSmoothing })}
              reset={
                shown.fontSmoothing !== DEFAULT_SETTINGS.fontSmoothing && {
                  label: t("Reset font smoothing to default"),
                  run: () => store.reset(["fontSmoothing"]),
                }
              }
            />
          )}
        </AdvancedSettings>
      </SettingsGroup>
    </SettingsSection>
  );
}

function FontRow({
  id,
  title,
  description,
  resetLabel,
  shown,
  store,
  family,
  size,
  fallback,
  suggestions,
  children,
}: {
  id: string;
  title: string;
  description: string;
  resetLabel: string;
  shown: Settings;
  store: AppearanceStore;
  family: FamilyKey;
  size: SizeKey;
  /** The family in use while none is typed. */
  fallback: string;
  suggestions: readonly string[];
  children: ReactNode;
}) {
  const t = useTranslation();
  const list = useId();
  const value = shown[family];
  const [draft, setDraft] = useState(unquoted(value));
  const [typing, setTyping] = useState(false);
  // Escape leaves the field by blurring it; that blur must not commit what was typed.
  const cancelled = useRef(false);
  // `value` is what is shown, preview included; Escape goes back to what it was when the field was entered.
  const entered = useRef(value);
  useEffect(() => {
    if (!typing) setDraft(unquoted(value));
  }, [value, typing]);
  const installed = useMemo(() => suggestions.filter(isFontInstalled), [suggestions]);
  const names = sanitizeFontFamilies(draft).split(", ").filter(Boolean);
  const missing = names.filter((name) => !isFontInstalled(name)).map((name) => name.replace(/"/g, ""));
  const note = !draft.trim()
    ? ""
    : !names.length
      ? t("Not a font name: use plain names separated by commas.")
      : missing.length
        ? t("Not found on this device: {names}. The next font in the list is used.", { names: missing.join(", ") })
        : "";
  const [min, max] = LIMITS[size];
  const sizes = Array.from({ length: max - min + 1 }, (_, index) => String(min + index));
  const isDefault = value === DEFAULT_SETTINGS[family] && shown[size] === DEFAULT_SETTINGS[size];
  return (
    <SettingsRow
      id={id}
      title={title}
      description={description}
      status={note && <span role="status">{note}</span>}
      reset={!isDefault && <SettingResetButton label={resetLabel} onReset={() => store.reset([family, size])} />}
      control={
        <>
          <div className="appearance-font">
            <Input
              label={t("{title} family", { title })}
              hideLabel
              value={draft}
              placeholder={fallback}
              list={list}
              maxLength={200}
              autoComplete="off"
              autoCapitalize="off"
              spellCheck={false}
              onFocus={() => {
                entered.current = value;
                setTyping(true);
              }}
              onChange={(event) => {
                setDraft(event.target.value);
                store.preview({ [family]: event.target.value });
              }}
              onBlur={() => {
                setTyping(false);
                if (cancelled.current) cancelled.current = false;
                else store.update({ [family]: draft });
              }}
              onKeyDown={(event) => {
                if (event.nativeEvent.isComposing || event.keyCode === 229) return;
                if (event.key === "Enter") event.currentTarget.blur();
                if (event.key !== "Escape") return;
                event.preventDefault();
                event.stopPropagation();
                cancelled.current = true;
                setDraft(unquoted(entered.current));
                store.preview(null);
                event.currentTarget.blur();
              }}
            />
            <datalist id={list}>
              {installed.map((name) => (
                <option key={name} value={name} />
              ))}
            </datalist>
          </div>
          <ChoiceSelect
            label={t("{title} size", { title })}
            value={String(shown[size])}
            options={sizes.map((value) => ({ value, label: `${value} px` }))}
            onChange={(value) => store.update({ [size]: Number(value) })}
          />
        </>
      }
    >
      <div className="appearance-samples">{children}</div>
    </SettingsRow>
  );
}

const unquoted = (list: string) =>
  list
    .split(",")
    .map((name) => name.trim().replace(/^"(.*)"$/, "$1"))
    .filter(Boolean)
    .join(", ");

/** The first family of `stack` this device has, by the name a person knows it by. */
function defaultFamily(stack: string, mac: boolean) {
  for (const quoted of stack.split(", ")) {
    if (quoted === "-apple-system") {
      if (mac) return "SF Pro";
      continue;
    }
    if (!GENERIC.test(quoted) && isFontInstalled(quoted)) return quoted.replace(/"/g, "");
  }
}

const GENERIC = /^(serif|sans-serif|monospace|system-ui|ui-monospace|cursive|fantasy)$/i;

let probe: CanvasRenderingContext2D | null | undefined;
const width = (font: string, text: string) => {
  probe ??= document.createElement("canvas").getContext("2d");
  if (!probe) return null;
  probe.font = `72px ${font}`;
  return probe.measureText(text).width;
};

/** Whether this device has `family`: it measures differently from each generic family it would otherwise fall back to. */
function isFontInstalled(family: string): boolean {
  const name = family.replace(/^["']|["']$/g, "");
  if (GENERIC.test(name)) return true;
  const text = "mmmmmmmmmmlli1O0@#Rag fjord";
  return ["monospace", "serif", "sans-serif"].some((generic) => {
    const base = width(generic, text);
    const own = width(`"${name}", ${generic}`, text);
    return base !== null && own !== null && own !== base;
  });
}

// ---- samples ---------------------------------------------------------------------------------------------------

function PromptSample() {
  return (
    <p className="appearance-sample composer-highlight-text" data-kind="prompt" data-testid="sample-prompt" dir="ltr">
      Use <span data-md="skill">$frontend-design</span> to fix the flaky test in{" "}
      <span data-md="file">@surface.test.ts</span> and align the header with{" "}
      <span data-md="file">@SettingsPanels.tsx</span> before shipping.
    </p>
  );
}

const CODE = `export function formatUser(user: User) {
  return user.name.toUpperCase();
  return \`\${user.name} <\${user.email}>\`; // 0O 1lI
}`;
/** The kind and the number of each line of `CODE`, and where its changed end starts. */
const CODE_LINES = [
  { number: 1 },
  { number: 2, kind: "remove", from: 19 },
  { number: 2, kind: "add", from: 9 },
  { number: 3 },
];

function CodeSample() {
  const lines = useHighlightedLines(CODE, "typescript");
  return (
    <div className="appearance-diff" data-testid="sample-code" dir="ltr">
      <div className="appearance-diff-head">
        <FileGlyph name="formatUser.ts" />
        <span className="flex-1">src/formatUser.ts</span>
        <DiffStat added={1} removed={1} className="text-xs" />
      </div>
      <div className="appearance-diff-code">
        {lines.map((line, index) => (
          <CodeLine key={index} {...line} {...CODE_LINES[index]!} />
        ))}
      </div>
    </div>
  );
}

function CodeLine({
  text,
  tokens = [{ content: text }],
  number,
  kind,
  from = Infinity,
}: {
  text: string;
  /** None until the kit has loaded the grammar. */
  tokens?: { content: string; htmlStyle?: Record<string, string> }[];
  number: number;
  kind?: string;
  from?: number;
}) {
  const starts = tokens.map((_, index) => tokens.slice(0, index).reduce((sum, token) => sum + token.content.length, 0));
  return (
    <div data-kind={kind}>
      <span className="appearance-diff-number">{number}</span>
      <span className="appearance-diff-text">
        {tokens.map((token, index) => (
          <span key={index} data-changed={starts[index]! >= from ? "" : undefined} style={token.htmlStyle}>
            {token.content}
          </span>
        ))}
      </span>
    </div>
  );
}

const PROMPT =
  "\x1b[1;32m→\x1b[0m \x1b[1;36magent\x1b[0m \x1b[1;34mgit:(\x1b[1;31mmain\x1b[1;34m)\x1b[0m \x1b[1;33m✗\x1b[0m ";
const TRANSCRIPT = [
  `${PROMPT}bun run dev`,
  "",
  "  \x1b[1;32mVITE\x1b[0m \x1b[32mv7.1.1\x1b[0m  \x1b[2mready in\x1b[0m \x1b[1m1.24s\x1b[0m",
  "",
  "  \x1b[32m→\x1b[0m  \x1b[2mLocal:\x1b[0m    \x1b[4;36mhttp://127.0.0.1:5173/\x1b[0m",
  "  \x1b[32m→\x1b[0m  \x1b[2mNetwork:\x1b[0m  \x1b[4;36mhttp://192.168.1.24:5173/\x1b[0m",
  "",
  "  \x1b[32m✓ 85 passed\x1b[0m   \x1b[33m△ 2 warnings\x1b[0m   \x1b[31m✗ 0 failed\x1b[0m",
  "",
  "  \x1b[42;30m READY \x1b[0m \x1b[2mwatching for changes, press\x1b[0m \x1b[1mq\x1b[0m \x1b[2mto quit\x1b[0m",
  "",
  PROMPT,
].join("\n");
const TERMINAL = parseAnsi(TRANSCRIPT);

function TerminalSample() {
  return (
    <pre className="appearance-terminal work-ansi" data-testid="sample-terminal" dir="ltr">
      {TERMINAL.map((spans, line) => (
        <Fragment key={line}>
          {line > 0 && "\n"}
          {spans.map((span, at) => (
            <Span key={at} span={span} />
          ))}
        </Fragment>
      ))}
      <span className="appearance-terminal-cursor" />
    </pre>
  );
}
