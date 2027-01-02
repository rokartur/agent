// The top of the appearance page: the three color schemes and the cards of the themes. Adapted from T3 Code,
// apps/web/src/components/settings/ThemeSettings.tsx, ThemeWireframe.tsx and ThemePreviewCircles.tsx at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button } from "@rokartur/ui/prompt-input";
import { useState } from "react";
import type { ColorScheme, Settings } from "./appearance-model";
import { circleStyle, previewColors, type PreviewColors } from "./appearance-preview";
import { knownThemes, type AppearanceStore, type State } from "./appearance-store";
import { supportsMode, type Mode, type Theme } from "./appearance-themes";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import type { IconName } from "../icons";
import { SettingsTooltip } from "./settings-layout";
import { ConfirmDialog } from "./tool-settings-layout";

const MODES = ["light", "dark"] as const;
export const slotOf = (mode: Mode) => (mode === "dark" ? "darkTheme" : "lightTheme");

const SCHEMES: readonly { value: ColorScheme; label: string; action: string }[] = [
  { value: "system", label: msg("System"), action: msg("Follow the system appearance") },
  { value: "light", label: msg("Light"), action: msg("Use light mode") },
  { value: "dark", label: msg("Dark"), action: msg("Use dark mode") },
];

export function SchemeTiles({
  settings,
  themes,
  choose,
}: {
  settings: Settings;
  themes: readonly Theme[];
  choose: (scheme: ColorScheme) => void;
}) {
  const t = useTranslation();
  const colorsOf = (mode: Mode) =>
    previewColors(themes.find((theme) => theme.id === settings[slotOf(mode)]) ?? themes[0]!, mode);
  return (
    <div role="group" aria-label={t("Appearance mode")} className="appearance-schemes">
      {SCHEMES.map(({ value, label, action }) => (
        <button
          key={value}
          type="button"
          aria-label={t(action)}
          aria-pressed={settings.scheme === value}
          className="appearance-scheme press"
          onClick={() => choose(value)}
        >
          <span aria-hidden className="appearance-wireframe">
            {value !== "dark" && <Pane colors={colorsOf("light")} clip={value === "system" ? "left" : undefined} />}
            {value !== "light" && <Pane colors={colorsOf("dark")} clip={value === "system" ? "right" : undefined} />}
          </span>
          <span className="appearance-scheme-label">{t(label)}</span>
        </button>
      ))}
    </div>
  );
}

const LINE = "rgb(127 127 127 / 0.25)";

/** The window in small: the sidebar, a message with its reply, the composer and the thread details card. */
function Pane({ colors, clip }: { colors: PreviewColors; clip?: "left" | "right" }) {
  const outlined = { backgroundColor: colors.surface, boxShadow: `inset 0 0 0 1px ${LINE}` };
  return (
    <span className="absolute inset-0" data-clip={clip} style={{ backgroundColor: colors.canvas }}>
      <span
        className="absolute inset-y-0 left-0 w-[22%]"
        style={{ backgroundColor: colors.sidebar, boxShadow: `inset -1px 0 0 ${LINE}` }}
      />
      <span className="absolute top-[8%] left-[3%] h-[8%] w-[16%] rounded-md" style={outlined} />
      <span
        className="absolute top-[22%] left-[3%] h-[7%] w-[16%] rounded-md"
        style={{ backgroundColor: colors.accentSurface }}
      />
      <span
        className="absolute top-[32%] left-[3%] h-[7%] w-[16%] rounded-md opacity-70"
        style={{ backgroundColor: colors.messageSurface }}
      />
      <span
        className="absolute top-[42%] left-[3%] h-[7%] w-[16%] rounded-md opacity-50"
        style={{ backgroundColor: colors.messageSurface }}
      />
      <span
        className="absolute top-[11%] right-[28%] h-[9%] w-[24%] rounded-control"
        style={{ backgroundColor: colors.messageSurface }}
      />
      <span className="absolute top-[28%] left-[27%] h-[5%] w-[34%] rounded-sm" style={{ backgroundColor: LINE }} />
      <span className="absolute top-[38%] left-[27%] h-[5%] w-[26%] rounded-sm" style={{ backgroundColor: LINE }} />
      <span
        className="absolute right-[6%] bottom-[8%] left-[26%] flex h-[15%] items-center justify-between rounded-md px-1"
        style={outlined}
      >
        <span className="block h-[26%] w-[34%] rounded-full opacity-70" style={{ backgroundColor: LINE }} />
        <span className="block aspect-square h-[58%] rounded-full" style={{ backgroundColor: colors.messageAction }} />
      </span>
      <span
        className="absolute top-[8%] right-[5%] h-[46%] w-[20%] rounded-control"
        style={{ ...outlined, boxShadow: `${outlined.boxShadow}, 0 2px 5px rgb(0 0 0 / 0.14)` }}
      >
        {["#34d399", colors.messageAction, "#fbbf24"].map((color, row) => (
          <span
            key={row}
            className="absolute right-[11%] left-[11%] flex h-[20%] items-center gap-1"
            style={{ top: `${10 + row * 30}%` }}
          >
            <span className="block aspect-square h-[26%] rounded-full opacity-55" style={{ backgroundColor: color }} />
            <span className="block h-[30%] w-[52%] rounded-sm" style={{ backgroundColor: LINE }} />
          </span>
        ))}
      </span>
    </span>
  );
}

export function ThemeCards({
  state,
  store,
  onCopy,
  onEdit,
  onExport,
}: {
  state: State;
  store: AppearanceStore;
  onCopy: (theme: Theme) => void;
  onEdit: (id: string) => void;
  onExport: (theme: Theme) => void;
}) {
  const t = useTranslation();
  const [removing, setRemoving] = useState<Theme | null>(null);
  const [problem, setProblem] = useState("");
  const { settings } = state;
  return (
    <>
      <div className="appearance-themes">
        {knownThemes(state).map((theme) => {
          const modes = MODES.filter((mode) => supportsMode(theme, mode));
          const use = (chosen: readonly Mode[]) =>
            store.update(Object.fromEntries(chosen.map((mode) => [slotOf(mode), theme.id])));
          const own = !theme.builtin && !theme.published;
          const useLabel =
            modes.length > 1
              ? t("Use for both light and dark")
              : modes[0] === "light"
                ? t("Use for light mode only")
                : t("Use for dark mode only");
          return (
            // The name is the button of the card for the keyboard; the pointer may press anywhere on it.
            <div key={theme.id} data-theme-id={theme.id} className="appearance-theme" onClick={() => use(modes)}>
              <div className="appearance-theme-modes">
                {modes.map((mode) => {
                  const picked = settings[slotOf(mode)] === theme.id;
                  const label = mode === "light" ? t("Use for light mode only") : t("Use for dark mode only");
                  return (
                    <SettingsTooltip key={mode} label={label}>
                      <button
                        type="button"
                        aria-label={`${label}: ${theme.name}`}
                        aria-pressed={picked}
                        className="appearance-theme-mode"
                        onClick={(event) => {
                          event.stopPropagation();
                          use([mode]);
                        }}
                      >
                        <span aria-hidden data-mode={mode} className="appearance-theme-circle">
                          <span style={circleStyle(previewColors(theme, mode), mode)} />
                        </span>
                        {picked && (
                          <span aria-hidden className="appearance-theme-badge">
                            <Icon name={mode === "light" ? "sun" : "moon"} className="size-3" />
                          </span>
                        )}
                      </button>
                    </SettingsTooltip>
                  );
                })}
              </div>
              <div className="appearance-theme-foot">
                <SettingsTooltip label={useLabel}>
                  <button
                    type="button"
                    dir="auto"
                    aria-label={t("Use {label} theme", { label: theme.name })}
                    className="appearance-theme-name"
                  >
                    {theme.name}
                  </button>
                </SettingsTooltip>
                <CardAction icon="copy" label={t("Duplicate theme")} onClick={() => onCopy(theme)} />
                {own && (
                  <>
                    <CardAction icon="pencil" label={t("Edit theme")} onClick={() => onEdit(theme.id)} />
                    <CardAction icon="upload" label={t("Export theme file")} onClick={() => onExport(theme)} />
                    <CardAction icon="delete" label={t("Remove theme")} onClick={() => setRemoving(theme)} />
                  </>
                )}
              </div>
            </div>
          );
        })}
      </div>
      <Notes state={state} />
      {removing && (
        <ConfirmDialog
          title={t("Remove “{label}”?", { label: removing.name })}
          description={t("You can bring it back anytime by importing its JSON file.")}
          confirmLabel={t("Remove theme")}
          danger
          onClose={() => {
            setRemoving(null);
            setProblem("");
          }}
          onConfirm={async () => {
            const removed = store.remove(removing.id);
            if (!removed.ok) setProblem(removed.error);
            return removed.ok;
          }}
        >
          {problem && (
            <p role="alert" className="text-sm text-danger">
              {problem}
            </p>
          )}
        </ConfirmDialog>
      )}
    </>
  );
}

function CardAction({ icon, label, onClick }: { icon: IconName; label: string; onClick: () => void }) {
  return (
    <SettingsTooltip label={label}>
      <Button
        size="icon-xs"
        variant="ghost"
        aria-label={label}
        onClick={(event) => {
          event.stopPropagation();
          onClick();
        }}
      >
        <Icon name={icon} className="size-3.5" />
      </Button>
    </SettingsTooltip>
  );
}

/** What the page says of the themes in use, when there is something to say. */
function Notes({ state }: { state: State }) {
  const t = useTranslation();
  const { settings } = state;
  const inUse = knownThemes(state).filter((theme) => MODES.some((mode) => settings[slotOf(mode)] === theme.id));
  const cssOff = !settings.allowCustomCss && inUse.some((theme) => theme.css);
  return (
    <>
      {state.publishedProblems.length > 0 && (
        <div className="settings-note">
          <p>{t("Files in the themes folder that are not used:")}</p>
          <ul className="list-disc pl-5">
            {state.publishedProblems.map((problem) => (
              <li key={problem}>{problem}</li>
            ))}
          </ul>
        </div>
      )}
      {cssOff && (
        <p className="settings-note">
          {t("This theme carries CSS that is off. Custom CSS is applied only after you allow it in the theme editor.")}
        </p>
      )}
      {/* Shown by appearance.css while the root element says a color of the theme was changed. */}
      <p className="appearance-legibility-note settings-note">
        {t(
          "This theme has text that could not be read on its backgrounds. Agent changed those colors as little as it takes to read it.",
        )}
      </p>
    </>
  );
}
