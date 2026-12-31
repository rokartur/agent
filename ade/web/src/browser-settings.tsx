// Settings → Browser: what the browser keeps on this device (browser-prefs.ts). The window hands the section to the
// settings page through its `sections`; at a project's scope the rows are drawn read-only, because no project
// overrides them.
// The rows, their text, order and ids are T3 Code's, apps/web/src/components/settings/IntegrationsSettings.tsx
// (BrowserSettingsPanel, BrowserProfilesSetting, BrowserSearchEngineSetting, BrowserViewportSetting,
// BrowserZoomSetting, BrowserAppearanceSetting) and settingsSearch.ts at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { Button, buttonClass } from "@rokartur/ui/button";
import { Switch } from "@rokartur/ui/switch";
import { Input } from "@rokartur/ui/input";
import { Menu, MenuContent, MenuGroup, MenuItem, MenuLabel, MenuSeparator, MenuTrigger } from "@rokartur/ui/menu";
import {
  SelectControl,
  SelectItem,
  SelectLabel,
  SelectList,
  SelectPopup,
  SelectRoot,
  SelectTrigger,
} from "@rokartur/ui/select";
import { SelectGroup, SelectGroupLabel } from "@ui-sdk/react/select";
import { useId, useState, type ReactNode } from "react";
import { isValidSearchTemplate, SEARCH_ENGINES, type SearchEngine } from "./browser-address";
import type {
  BrowserImportSource_Serialize as BrowserImportSource,
  BrowserImportSources_Serialize as BrowserImportSources,
} from "./bindings";
import { BrowserImportWizard } from "./browser-import-wizard";
import { browserImportSources, browserProfileClear } from "./browser-ipc";
import { ZOOM_LEVELS, zoomLabel } from "./browser-keys";
import {
  APPEARANCE_IDS,
  browserPreferences,
  CUSTOM_SEARCH_URL_MAX_LENGTH,
  DEFAULT_BROWSER_PREFERENCES,
  isBuiltInProfile,
  keptProfiles,
  PROFILE_MAX_COUNT,
  PROFILE_NAME_MAX_LENGTH,
  SEARCH_ENGINE_IDS,
  useBrowserPreferences,
  withProfileAdded,
  withProfileRemoved,
  withProfileRenamed,
  type BrowserProfile,
} from "./browser-prefs";
import {
  FILL_VIEWPORT,
  isViewportSize,
  presetViewport,
  VIEWPORT_MAX_DIMENSION,
  VIEWPORT_MIN_DIMENSION,
  VIEWPORT_PRESETS,
  type ViewportSetting,
} from "./browser-viewport";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import {
  AdvancedSettings,
  SettingResetButton,
  SettingsGroup,
  SettingsInertControl,
  SettingsRow,
  SettingsSection,
} from "./settings-layout";
import type { SettingsSectionDefinition } from "./settings-sections";
import { RecordingControls } from "./browser-recording-bar";
import { ConfirmDialog } from "./tool-settings-layout";

export const BROWSER_SECTION = "browser";
/** The ids of the rows, which the search and links land on. */
export const PROFILES_ROW = "browser-profiles";
export const SEARCH_ENGINE_ROW = "browser-search-engine";
export const CUSTOM_SEARCH_URL_ROW = "browser-custom-search-url";
export const DEFAULT_VIEWPORT_ROW = "browser-default-viewport";
export const DEFAULT_ZOOM_ROW = "browser-default-zoom";
export const DEFAULT_APPEARANCE_ROW = "browser-default-appearance";

const FILL = "fill";
const RESPONSIVE = "responsive";
/** The size "Responsive" starts from when the default was the panel's own. */
const RESPONSIVE_SEED_SIZE = { width: 1280, height: 800 } as const;

/** Why a device preference takes no input at a project's scope; the settings page's own words. */
const DEVICE_ONLY_REASON = msg("Saved on this device. Select This device to change it.");

/** The engine's name in the list; "Custom" is the only one that is a word. */
export const searchEngineLabel = (engine: SearchEngine) =>
  engine === "custom" ? msg("Custom") : SEARCH_ENGINES[engine].label;

/**
 * The section for the settings page's `sections`: after Threads in Agents, where T3 Code has it. The page picks a
 * scope, as it will for what a project may override; every row here is this device's.
 */
export function browserSettingsSection(): SettingsSectionDefinition {
  return {
    id: BROWSER_SECTION,
    title: msg("Browser"),
    group: "agents",
    icon: "globe",
    after: "threads",
    generated: "Browser",
    search: [
      { id: PROFILES_ROW, title: msg("Browser profiles"), searchTerms: [msg("Browsing")] },
      {
        id: "browser-floating-preview",
        title: msg("Floating browser preview"),
        searchTerms: [msg("Picture-in-Picture agent pages")],
      },
      {
        id: "browser-recording",
        title: msg("Tab recording"),
        searchTerms: [msg("Frames per second"), msg("Clicks"), msg("Browser shortcuts"), msg("Cursor")],
      },
      { id: "browser-open-links", title: msg("Open links in"), searchTerms: [msg("terminal system built-in")] },
      { id: "browser-default-profile", title: msg("Default browser profile"), targetId: PROFILES_ROW },
      {
        id: SEARCH_ENGINE_ROW,
        title: msg("Search engine"),
        searchTerms: [msg("address bar duckduckgo google bing brave kagi ecosia custom url")],
      },
      {
        id: DEFAULT_VIEWPORT_ROW,
        title: msg("Default browser viewport"),
        searchTerms: [msg("preview size width height device desktop mobile rotate")],
      },
      {
        id: DEFAULT_ZOOM_ROW,
        title: msg("Default browser zoom"),
        searchTerms: [msg("preview page scale tabs percent")],
      },
      {
        id: DEFAULT_APPEARANCE_ROW,
        title: msg("Default browser appearance"),
        searchTerms: [msg("preview color scheme light dark system os")],
      },
    ],
    render: (context) => <BrowserSettings readOnly={context.project !== undefined} />,
  };
}

/** A text field that writes when the user is done with it: on Enter and on leaving. Escape takes the stored value back. */
function DraftInput({
  label,
  value,
  placeholder,
  maxLength,
  describedBy,
  disabled,
  onCommit,
}: {
  label: string;
  value: string;
  placeholder?: string;
  maxLength: number;
  describedBy?: string;
  disabled?: boolean;
  onCommit: (next: string) => void;
}) {
  const [draft, setDraft] = useState(value);
  // Another window, or the reset beside the row, changed what is stored.
  const [stored, setStored] = useState(value);
  if (stored !== value) {
    setStored(value);
    setDraft(value);
  }
  const commit = () => {
    if (draft !== value) onCommit(draft);
  };
  return (
    <Input
      label={label}
      hideLabel
      aria-describedby={describedBy}
      placeholder={placeholder}
      maxLength={maxLength}
      disabled={disabled}
      autoCapitalize="none"
      autoCorrect="off"
      spellCheck={false}
      value={draft}
      onChange={(event) => setDraft(event.target.value)}
      onBlur={commit}
      onKeyDown={(event) => {
        if (event.key === "Enter") {
          event.preventDefault();
          commit();
        } else if (event.key === "Escape" && draft !== value) {
          // The page's own Escape closes Settings; a draft is put back first.
          event.stopPropagation();
          setDraft(value);
        }
      }}
    />
  );
}

export function BrowserSettings({ readOnly }: { readOnly: boolean }) {
  const t = useTranslation();
  const preferences = useBrowserPreferences();
  const previewTitle = useId();
  const recordingTitle = useId();
  const linksTitle = useId();
  const engineTitle = useId();
  const customTitle = useId();
  const customStatus = useId();
  const reason = t(DEVICE_ONLY_REASON);
  const guard = (titleId: string, control: ReactNode) =>
    readOnly ? (
      <SettingsInertControl titleId={titleId} reason={reason}>
        {control}
      </SettingsInertControl>
    ) : (
      control
    );
  const { searchEngine, customSearchUrl } = preferences;
  const changed =
    searchEngine !== DEFAULT_BROWSER_PREFERENCES.searchEngine ||
    customSearchUrl !== DEFAULT_BROWSER_PREFERENCES.customSearchUrl;
  const usable = isValidSearchTemplate(customSearchUrl);

  return (
    <SettingsSection id="browser" title={t("Browsing")}>
      <SettingsGroup>
        <BrowserProfilesSetting readOnly={readOnly} />
        <SettingsRow
          id="browser-floating-preview"
          title={t("Floating browser preview")}
          titleId={previewTitle}
          description={t("Show pages opened by the agent over the conversation. Turn off to use the browser panel.")}
          reset={
            !preferences.browserAutoShowFloatingPreview && !readOnly ? (
              <SettingResetButton
                label={t("Reset floating browser preview")}
                onReset={() => browserPreferences.reset(["browserAutoShowFloatingPreview"])}
              />
            ) : undefined
          }
          control={guard(
            previewTitle,
            <Switch
              aria-labelledby={previewTitle}
              checked={preferences.browserAutoShowFloatingPreview}
              onCheckedChange={(value) => browserPreferences.set({ browserAutoShowFloatingPreview: value })}
            />,
          )}
        />
        <SettingsRow
          id="browser-recording"
          title={t("Tab recording")}
          titleId={recordingTitle}
          description={t("Choose the target frame rate and overlays for recordings saved in Downloads.")}
          control={guard(recordingTitle, <RecordingControls />)}
        />
        <SettingsRow
          id="browser-open-links"
          title={t("Open links in")}
          titleId={linksTitle}
          description={t("Where to open web links from the terminal.")}
          reset={
            preferences.openLinksIn !== DEFAULT_BROWSER_PREFERENCES.openLinksIn && !readOnly ? (
              <SettingResetButton
                label={t("Reset open links in to default")}
                onReset={() => browserPreferences.reset(["openLinksIn"])}
              />
            ) : undefined
          }
          control={guard(
            linksTitle,
            <SelectRoot
              label={t("Open links in")}
              options={[
                { value: "system", label: t("System browser") },
                { value: "builtin", label: t("Built-in browser") },
              ]}
              value={preferences.openLinksIn}
              onValueChange={(value) => {
                if (value === "system" || value === "builtin") browserPreferences.set({ openLinksIn: value });
              }}
            >
              <SelectLabel className="sr-only" />
              <SelectControl>
                <SelectTrigger />
                <SelectPopup />
              </SelectControl>
            </SelectRoot>,
          )}
        />
        <SettingsRow
          id={SEARCH_ENGINE_ROW}
          title={t("Search engine")}
          titleId={engineTitle}
          description={t("What the address bar searches when you type something that isn't a URL.")}
          reset={
            changed && !readOnly ? (
              <SettingResetButton
                label={t("Reset search engine to default")}
                onReset={() => browserPreferences.reset(["searchEngine", "customSearchUrl"])}
              />
            ) : undefined
          }
          control={guard(
            engineTitle,
            <SelectRoot
              label={t("Search engine")}
              options={SEARCH_ENGINE_IDS.map((engine) => ({ value: engine, label: t(searchEngineLabel(engine)) }))}
              value={searchEngine}
              onValueChange={(value) => {
                const next = SEARCH_ENGINE_IDS.find((engine) => engine === value);
                if (next) browserPreferences.set({ searchEngine: next });
              }}
            >
              <SelectLabel className="sr-only" />
              <SelectControl>
                <SelectTrigger />
                <SelectPopup />
              </SelectControl>
            </SelectRoot>,
          )}
        />
        {searchEngine === "custom" && (
          <SettingsRow
            id={CUSTOM_SEARCH_URL_ROW}
            title={t("Custom search URL")}
            titleId={customTitle}
            description={t("Use %s where the search terms go.")}
            status={
              usable ? undefined : t("Enter an http or https URL containing %s. Searches use DuckDuckGo until then.")
            }
            statusId={customStatus}
            control={guard(
              customTitle,
              <DraftInput
                label={t("Custom search URL")}
                value={customSearchUrl}
                placeholder="https://example.com/search?q=%s"
                maxLength={CUSTOM_SEARCH_URL_MAX_LENGTH}
                describedBy={usable ? undefined : customStatus}
                onCommit={(next) => browserPreferences.set({ customSearchUrl: next.trim() })}
              />,
            )}
          />
        )}
      </SettingsGroup>
      <AdvancedSettings targetIds={[DEFAULT_VIEWPORT_ROW, DEFAULT_ZOOM_ROW, DEFAULT_APPEARANCE_ROW]}>
        <SettingsGroup>
          <BrowserViewportSetting guard={guard} readOnly={readOnly} />
          <BrowserZoomSetting guard={guard} readOnly={readOnly} />
          <BrowserAppearanceSetting guard={guard} readOnly={readOnly} />
        </SettingsGroup>
      </AdvancedSettings>
    </SettingsSection>
  );
}

type Guard = (titleId: string, control: ReactNode) => ReactNode;

/** What the list shows as chosen for a default viewport. */
export const viewportChoice = (viewport: ViewportSetting): string =>
  viewport.kind === "fill" ? FILL : viewport.kind === "preset" ? viewport.preset : RESPONSIVE;

/** The default viewport after `choice` was picked from the list; a size already set is kept for "Responsive". */
export function chooseViewport(current: ViewportSetting, choice: string): ViewportSetting {
  if (choice === FILL) return FILL_VIEWPORT;
  if (choice === RESPONSIVE) {
    const size = current.kind === "fill" ? RESPONSIVE_SEED_SIZE : current;
    return { kind: "freeform", width: size.width, height: size.height };
  }
  const preset = VIEWPORT_PRESETS.find((candidate) => candidate.id === choice);
  return preset ? presetViewport(preset.id) : current;
}

/** The default viewport with one side typed in: a size of its own, or what it was when the number is not a size. */
export function withViewportDimension(
  current: ViewportSetting,
  axis: "width" | "height",
  typed: string,
): ViewportSetting {
  if (current.kind === "fill" || typed.trim() === "") return current;
  const next = { width: current.width, height: current.height, [axis]: Number(typed) };
  if (!isViewportSize(next) || (next.width === current.width && next.height === current.height)) return current;
  return { kind: "freeform", ...next };
}

function BrowserViewportSetting({ guard, readOnly }: { guard: Guard; readOnly: boolean }) {
  const t = useTranslation();
  const { defaultViewport: viewport } = useBrowserPreferences();
  const title = useId();
  const sized = viewport.kind === "fill" ? null : viewport;
  const options = [
    { value: FILL, label: t("Fill panel") },
    { value: RESPONSIVE, label: t("Responsive") },
    ...VIEWPORT_PRESETS.map((preset) => ({ value: preset.id, label: preset.label })),
  ];
  const set = (next: ViewportSetting) => browserPreferences.set({ defaultViewport: next });
  const upright = sized !== null && sized.height >= sized.width;
  return (
    <SettingsRow
      id={DEFAULT_VIEWPORT_ROW}
      title={t("Default browser viewport")}
      titleId={title}
      description={t("Tab size for you and agents. Fill fits the panel; other sizes show the device toolbar.")}
      reset={
        sized && !readOnly ? (
          <SettingResetButton
            label={t("Reset default browser viewport to default")}
            onReset={() => browserPreferences.reset(["defaultViewport"])}
          />
        ) : undefined
      }
      control={guard(
        title,
        <div className="flex flex-wrap items-center justify-end gap-2">
          <SelectRoot
            label={t("Default browser viewport")}
            options={options}
            value={viewportChoice(viewport)}
            onValueChange={(choice) => set(chooseViewport(viewport, choice))}
          >
            <SelectLabel className="sr-only" />
            <SelectControl>
              <SelectTrigger />
              <SelectPopup>
                <SelectList>
                  <SelectItem option={options[0]!} />
                  <SelectItem option={options[1]!} />
                  <SelectGroup>
                    <SelectGroupLabel className="px-2.5 pt-1.5 pb-1 text-xs text-muted">
                      {t("Standard")}
                    </SelectGroupLabel>
                    {VIEWPORT_PRESETS.map((preset) => (
                      <SelectItem
                        key={preset.id}
                        label={preset.label}
                        option={{ value: preset.id, label: preset.label }}
                      >
                        {`${preset.label}  ${preset.detail}`}
                      </SelectItem>
                    ))}
                  </SelectGroup>
                </SelectList>
              </SelectPopup>
            </SelectControl>
          </SelectRoot>
          {sized && (
            <>
              {(["width", "height"] as const).map((axis) => (
                <span key={axis} className="flex w-20 items-center gap-1">
                  {axis === "height" && <span className="text-xs text-muted">×</span>}
                  <DraftInput
                    label={axis === "width" ? t("Default viewport width") : t("Default viewport height")}
                    value={String(sized[axis])}
                    maxLength={String(VIEWPORT_MAX_DIMENSION).length}
                    placeholder={String(VIEWPORT_MIN_DIMENSION)}
                    onCommit={(typed) => set(withViewportDimension(viewport, axis, typed))}
                  />
                </span>
              ))}
              <Button
                type="button"
                variant="ghost"
                size="sm"
                aria-label={upright ? t("Rotate to landscape") : t("Rotate to portrait")}
                onClick={() => set({ ...sized, width: sized.height, height: sized.width })}
              >
                {t("Rotate")}
              </Button>
            </>
          )}
        </div>,
      )}
    />
  );
}

function BrowserZoomSetting({ guard, readOnly }: { guard: Guard; readOnly: boolean }) {
  const t = useTranslation();
  const { defaultZoom } = useBrowserPreferences();
  const title = useId();
  return (
    <SettingsRow
      id={DEFAULT_ZOOM_ROW}
      title={t("Default browser zoom")}
      titleId={title}
      description={t("Page zoom applied to new browser tabs.")}
      reset={
        defaultZoom !== DEFAULT_BROWSER_PREFERENCES.defaultZoom && !readOnly ? (
          <SettingResetButton
            label={t("Reset default browser zoom to default")}
            onReset={() => browserPreferences.reset(["defaultZoom"])}
          />
        ) : undefined
      }
      control={guard(
        title,
        <SelectRoot
          label={t("Default browser zoom")}
          options={ZOOM_LEVELS.map((level) => ({ value: String(level), label: zoomLabel(level) }))}
          value={String(defaultZoom)}
          onValueChange={(value) => {
            const next = ZOOM_LEVELS.find((level) => String(level) === value);
            if (next !== undefined) browserPreferences.set({ defaultZoom: next });
          }}
        >
          <SelectLabel className="sr-only" />
          <SelectControl>
            <SelectTrigger />
            <SelectPopup />
          </SelectControl>
        </SelectRoot>,
      )}
    />
  );
}

const APPEARANCE_LABELS = { system: msg("System"), light: msg("Light"), dark: msg("Dark") } as const;

function BrowserAppearanceSetting({ guard, readOnly }: { guard: Guard; readOnly: boolean }) {
  const t = useTranslation();
  const { defaultAppearance } = useBrowserPreferences();
  const title = useId();
  return (
    <SettingsRow
      id={DEFAULT_APPEARANCE_ROW}
      title={t("Default browser appearance")}
      titleId={title}
      description={t("The color scheme pages are told to prefer. System follows your OS setting.")}
      reset={
        defaultAppearance !== DEFAULT_BROWSER_PREFERENCES.defaultAppearance && !readOnly ? (
          <SettingResetButton
            label={t("Reset default browser appearance to default")}
            onReset={() => browserPreferences.reset(["defaultAppearance"])}
          />
        ) : undefined
      }
      control={guard(
        title,
        <SelectRoot
          label={t("Default browser appearance")}
          options={APPEARANCE_IDS.map((appearance) => ({ value: appearance, label: t(APPEARANCE_LABELS[appearance]) }))}
          value={defaultAppearance}
          onValueChange={(value) => {
            const next = APPEARANCE_IDS.find((appearance) => appearance === value);
            if (next) browserPreferences.set({ defaultAppearance: next });
          }}
        >
          <SelectLabel className="sr-only" />
          <SelectControl>
            <SelectTrigger />
            <SelectPopup />
          </SelectControl>
        </SelectRoot>,
      )}
    />
  );
}

/** The browsers in the menu that adds a profile; `found` is null while they are looked for. */
export function ImportSourceItems({
  found,
  onImport,
}: {
  found: BrowserImportSources | null;
  onImport: (source: BrowserImportSource) => void;
}) {
  const t = useTranslation();
  if (found === null || found.deniedBy !== null || found.sources.length === 0) {
    const why =
      found === null
        ? t("Looking for browsers…")
        : found.deniedBy !== null
          ? t("{organization}'s policy does not allow importing browser cookies.", { organization: found.deniedBy })
          : t("No supported browsers found");
    return (
      <MenuItem value="import-none" label={why} disabled className="max-w-72 whitespace-normal">
        {why}
      </MenuItem>
    );
  }
  return found.sources.map((source) => (
    <MenuItem key={source.id} value={`import-${source.id}`} label={source.name} onSelect={() => onImport(source)}>
      {source.name}
    </MenuItem>
  ));
}

/**
 * The profiles that keep something, each with its name to change, the mark of the one new tabs open in, and what can be
 * done to it: made the default, cleared, removed with all it kept. Incognito is not listed: it keeps nothing.
 */
function BrowserProfilesSetting({ readOnly }: { readOnly: boolean }) {
  const t = useTranslation();
  const preferences = useBrowserPreferences();
  const title = useId();
  const [removing, setRemoving] = useState<BrowserProfile | null>(null);
  const [removalError, setRemovalError] = useState<string | null>(null);
  const [notice, setNotice] = useState<{ text: string; failed: boolean } | null>(null);
  const profiles = keptProfiles(preferences);
  const atLimit = preferences.profiles.length >= PROFILE_MAX_COUNT;
  const [found, setFound] = useState<BrowserImportSources | null>(null);
  const [importing, setImporting] = useState<BrowserImportSource | null>(null);

  // Each time the menu opens: a browser may have been installed, or quit, since.
  const look = () =>
    void browserImportSources().then(setFound, () => setFound((known) => known ?? { deniedBy: null, sources: [] }));
  const add = () => {
    // The stored list, not the one drawn: two quick clicks would otherwise make the same profile twice.
    const added = withProfileAdded(browserPreferences.get(), t("New profile"));
    if (added) browserPreferences.set({ profiles: added.profiles });
  };
  const clear = (profile: BrowserProfile) => {
    setNotice(null);
    void browserProfileClear(profile.id, false).then(
      () => setNotice({ text: t("Cleared {name}'s cookies and cache", { name: profile.name }), failed: false }),
      () => setNotice({ text: t("Could not clear {name}'s data", { name: profile.name }), failed: true }),
    );
  };
  const remove = async (profile: BrowserProfile) => {
    setRemovalError(null);
    try {
      // The data first: a profile still listed can be removed again, one that is gone cannot.
      await browserProfileClear(profile.id, true);
    } catch {
      // The question stays, with why it is still there.
      setRemovalError(t("Profile data could not be deleted. Try again."));
      return false;
    }
    browserPreferences.set(withProfileRemoved(browserPreferences.get(), profile.id));
    setNotice(null);
    return true;
  };

  return (
    <SettingsRow
      id={PROFILES_ROW}
      title={t("Browser profiles")}
      titleId={title}
      description={t("Profiles separate cookies and logins. An incognito tab keeps nothing once it is closed.")}
      status={notice ? <span className={notice.failed ? "text-danger" : undefined}>{notice.text}</span> : undefined}
      control={
        <Menu onOpenChange={(open) => open && look()}>
          <MenuTrigger disabled={readOnly} className={buttonClass({ variant: "secondary", size: "sm" })}>
            <Icon name="plus" className="size-3.5" />
            {t("Add profile")}
          </MenuTrigger>
          <MenuContent align="end">
            <MenuItem value="blank" label={t("Blank profile")} disabled={atLimit} onSelect={add}>
              {t("Blank profile")}
            </MenuItem>
            {atLimit && (
              <MenuItem value="limit" label={t("You’ve reached the profile limit")} disabled>
                {t("You’ve reached the profile limit")}
              </MenuItem>
            )}
            <MenuSeparator />
            <MenuGroup>
              <MenuLabel>{t("Import from")}</MenuLabel>
              <ImportSourceItems found={found} onImport={setImporting} />
            </MenuGroup>
          </MenuContent>
        </Menu>
      }
    >
      <ul aria-labelledby={title} className="mt-2 overflow-hidden rounded-lg border border-border-subtle">
        {profiles.map((profile, index) => {
          const builtIn = isBuiltInProfile(profile.id);
          const isDefault = profile.id === preferences.defaultProfileId;
          const name = builtIn ? t(profile.name) : profile.name;
          return (
            <li
              key={profile.id}
              data-browser-profile={profile.id}
              className={`flex items-center gap-3 px-3 py-2 ${index > 0 ? "border-t border-border-subtle" : ""}`}
            >
              <span className="flex min-w-0 flex-1 items-center gap-2">
                {builtIn ? (
                  <span className="truncate text-sm">{name}</span>
                ) : (
                  <span className="w-full max-w-56">
                    <DraftInput
                      label={t("Rename {name}", { name })}
                      value={profile.name}
                      maxLength={PROFILE_NAME_MAX_LENGTH}
                      disabled={readOnly}
                      onCommit={(next) =>
                        browserPreferences.set(withProfileRenamed(browserPreferences.get(), profile.id, next))
                      }
                    />
                  </span>
                )}
                {isDefault && (
                  <span className="rounded-md bg-surface-muted px-1.5 py-0.5 text-xs text-secondary">
                    {t("Default")}
                  </span>
                )}
              </span>
              <Menu>
                <MenuTrigger
                  aria-label={t("{name} options", { name })}
                  disabled={readOnly}
                  className="rounded-md p-1.5 text-secondary hover:bg-surface-muted hover:text-foreground disabled:opacity-40"
                >
                  <Icon name="ellipsis-vertical" />
                </MenuTrigger>
                <MenuContent align="end">
                  <MenuItem
                    value="default"
                    label={t("Set as default")}
                    disabled={isDefault}
                    onSelect={() => browserPreferences.set({ defaultProfileId: profile.id })}
                  >
                    {t("Set as default")}
                  </MenuItem>
                  <MenuItem value="clear" label={t("Clear cookies and cache")} onSelect={() => clear(profile)}>
                    {t("Clear cookies and cache")}
                  </MenuItem>
                  {!builtIn && (
                    <MenuItem
                      value="remove"
                      label={t("Remove profile and data")}
                      variant="danger"
                      onSelect={() => setRemoving(profile)}
                    >
                      {t("Remove profile and data")}
                    </MenuItem>
                  )}
                </MenuContent>
              </Menu>
            </li>
          );
        })}
      </ul>
      {importing && <BrowserImportWizard initial={importing} onClose={() => setImporting(null)} />}
      {removing && (
        <ConfirmDialog
          title={t("Remove “{name}”?", { name: removing.name })}
          description={t(
            "Its cookies and logins are deleted. Tabs already open in this profile stay open until you close them.",
          )}
          confirmLabel={t("Remove profile")}
          danger
          onConfirm={() => remove(removing)}
          onClose={() => {
            setRemoving(null);
            setRemovalError(null);
          }}
        >
          {removalError && (
            <p aria-live="polite" className="text-sm text-danger">
              {removalError}
            </p>
          )}
        </ConfirmDialog>
      )}
    </SettingsRow>
  );
}
