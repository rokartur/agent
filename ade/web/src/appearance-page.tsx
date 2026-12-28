// The appearance page (T3-143, T3-144, T3-145): color scheme and themes, contrast and glass, layout and motion,
// typography. Every control previews as it moves and commits as one undo step; the state is appearance-store.ts.
//
// A row a link or a settings search result can ask for carries the id T3 Code's search knows it by (`ROWS` of the
// model), and `target` names the one asked for: the fold that holds it opens, and the composer's and the terminal's
// font rows turn "Separate fonts" on, since they are only there with it.
import { Button } from "@rokartur/ui/button";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { BackdropCards } from "./appearance-backdrops";
import { AccentPicker, AppIconPicker } from "./appearance-icons";
import { Choice, Fold, FontField, Range, Row, Section, Select, Toggle } from "./appearance-controls";
import { appearanceStore, useAppearance } from "./appearance";
import { readEnv } from "./appearance-apply";
import { DEFAULT_SETTINGS, LIMITS, ROWS, resolveEffective, revealOf, type Settings } from "./appearance-model";
import { knownThemes } from "./appearance-store";
import { ExportDialog, ImportDialog, ThemeCards, ThemeEditor, slotOf } from "./appearance-themes-panel";
import { supportsMode, type Mode, type Theme } from "./appearance-themes";
import { platformContext } from "./keys-context";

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

/**
 * Whether a fold is open: as the user left it, and opened for them when `wanted` turns true, as it does when the
 * row asked for is inside.
 */
function useFold(wanted: boolean) {
  const [open, setOpen] = useState(wanted);
  const [was, setWas] = useState(wanted);
  if (was !== wanted) {
    setWas(wanted);
    if (wanted) setOpen(true);
  }
  return [open, setOpen] as const;
}

const px = (value: number) => `${value} px`;
const ms = (value: number) => (value === 0 ? "Off" : `${value} ms`);
const percent = (value: number) => `${value}%`;

/** What keeps Escape while it is open: the page's own dialogs close on it. */
const DIALOG = '[role="dialog"], [role="alertdialog"]';

/** Escape pressed once, that nothing has taken yet and no dialog is waiting for. */
const leaves = (event: KeyboardEvent) =>
  event.key === "Escape" &&
  !event.defaultPrevented &&
  !event.repeat &&
  !event.isComposing &&
  !document.querySelector(DIALOG);

const editable = (target: EventTarget | null) =>
  target instanceof HTMLElement &&
  (target.isContentEditable ||
    target.tagName === "TEXTAREA" ||
    target.tagName === "SELECT" ||
    (target.tagName === "INPUT" &&
      !["range", "checkbox", "radio", "button"].includes((target as HTMLInputElement).type)));

export function AppearancePage({
  close,
  target = "",
}: {
  close: () => void;
  /** The row a link or a settings search result asked for, by its id in `ROWS`; empty when none was. */
  target?: string;
}) {
  const store = appearanceStore();
  const state = useAppearance();
  const env = readEnv();
  const effective = resolveEffective(state.shown, env);
  const mode: Mode = effective.mode;
  const mod = env.mac ? "⌘" : "Ctrl";
  const [editing, setEditing] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const [exporting, setExporting] = useState<Theme | null>(null);
  const [message, setMessage] = useState("");
  const [demoOpen, setDemoOpen] = useState(true);
  const [advanced, setAdvanced] = useFold(revealOf(target).fold === "layout");
  const heading = useRef<HTMLHeadingElement>(null);
  const page = useRef<HTMLElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  const wasEditing = useRef(false);

  const say = (text: string) => setMessage(text);
  const themes = knownThemes(state);
  const editedTheme = editing ? themes.find((theme) => theme.id === editing) : undefined;
  const set = (patch: Partial<Settings>) => store.update(patch);
  const preview = (patch: Partial<Settings>) => store.preview(patch);

  useEffect(() => heading.current?.focus(), []);
  // A theme can disappear under the editor (undo, another window): the editor goes with it.
  useEffect(() => {
    if (editing && !editedTheme) setEditing(null);
  }, [editing, editedTheme]);

  /** Opens the editor on `id`, or closes it. What had the focus when it opened is where the focus returns to. */
  const edit = (id: string | null) => {
    if (id && !editing) opener.current = document.activeElement instanceof HTMLElement ? document.activeElement : null;
    setEditing(id);
  };
  // The editor takes what had the focus with it when it closes, and a key pressed with the focus on nothing is not
  // the page's any more: the focus goes back to what opened the editor, or to the heading when that is gone too.
  useLayoutEffect(() => {
    const closed = wasEditing.current && !editing;
    wasEditing.current = !!editing;
    if (!closed || (document.activeElement && document.activeElement !== document.body)) return;
    (opener.current?.isConnected ? opener.current : heading.current)?.focus();
  }, [editing]);

  // Escape leaves the editor first, then the page, and is marked as taken: nothing else acts on the same press.
  const leave = (event: { preventDefault: () => void }) => {
    event.preventDefault();
    if (editing) edit(null);
    else close();
  };
  // A theme's CSS can hide what has the focus, and the focus is then on nothing. Escape still leaves: it is heard on
  // the root element, ahead of the keys the window hears on the document, which are for the thread under this page.
  useEffect(() => {
    const root = document.documentElement;
    const onKey = (event: KeyboardEvent) => {
      if (leaves(event) && (event.target === document.body || event.target === root)) leave(event);
    };
    root.addEventListener("keydown", onKey);
    return () => root.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [editing, close]);

  // Keys of the page: undo and redo outside a text field, the theme editor, and the way out.
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      if (event.isComposing || event.getModifierState("AltGraph")) return;
      const modifier = env.mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
      if (modifier && !event.altKey && event.code === "KeyZ" && !editable(event.target)) {
        event.preventDefault();
        if (event.shiftKey) store.redo();
        else store.undo();
        say(event.shiftKey ? "Redone." : "Undone.");
      } else if (modifier && !event.altKey && !env.mac && event.code === "KeyY" && !editable(event.target)) {
        event.preventDefault();
        store.redo();
        say("Redone.");
      } else if (modifier && event.altKey && event.shiftKey && event.code === "KeyT") {
        event.preventDefault();
        edit(editing ? null : (state.shown[slotOf(mode)] ?? "agent"));
      }
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [store, mode, state.shown, env.mac, editing]);

  const themeOptions = (forMode: Mode) =>
    themes.filter((theme) => supportsMode(theme, forMode)).map((theme) => ({ value: theme.id, label: theme.name }));

  const undoLabel = useMemo(() => (state.canUndo ? "Undo" : "Nothing to undo"), [state.canUndo]);

  return (
    <section
      ref={page}
      aria-label="Appearance"
      className="appearance-page flex min-h-0 flex-1 flex-col gap-3 p-4"
      onKeyDown={(event) => {
        if (leaves(event.nativeEvent)) leave(event);
      }}
    >
      <header className="flex flex-wrap items-center gap-2">
        <h1 ref={heading} tabIndex={-1} className="text-lg font-medium">
          Appearance
        </h1>
        <div className="flex-1" />
        <Button
          variant="ghost"
          disabled={!state.canUndo}
          aria-label={undoLabel}
          onClick={() => {
            store.undo();
            say("Undone.");
          }}
        >
          Undo
        </Button>
        <Button
          variant="ghost"
          disabled={!state.canRedo}
          onClick={() => {
            store.redo();
            say("Redone.");
          }}
        >
          Redo
        </Button>
        <Button variant="ghost" onClick={close}>
          Done
        </Button>
      </header>
      <div role="status" aria-live="polite" className="min-h-5 text-sm text-secondary">
        {message}
      </div>
      {state.saveError && (
        <p role="alert" className="text-sm text-danger">
          {state.saveError}
        </p>
      )}
      {state.status === "damaged" && (
        <p role="status" className="text-sm text-secondary">
          The saved appearance could not be read, so the defaults are shown. The next change replaces it.
        </p>
      )}

      <div className="flex min-h-0 flex-1 flex-col overflow-y-auto">
        <div className="appearance-body">
          <Section title="Color">
            <Row
              id={ROWS.scheme}
              title="Color scheme"
              description="System follows the light or dark setting of your computer."
            >
              <Choice
                label="Color scheme"
                options={[
                  { value: "system", label: "System" },
                  { value: "light", label: "Light" },
                  { value: "dark", label: "Dark" },
                ]}
                value={state.shown.scheme}
                onChange={(scheme) => set({ scheme })}
              />
            </Row>
            <Row
              id={ROWS.accent}
              title="Accent color"
              description="Buttons, switches, links, the text selection and the focus ring. Auto takes the theme's color or your computer's."
            >
              <AccentPicker
                current={state.settings.accent}
                choose={(accent, name) => {
                  set({ accent });
                  say(`${name} is the accent color.`);
                }}
              />
            </Row>
            <Row title="Light theme" description="Used when the interface is light.">
              <Select
                label="Light theme"
                options={themeOptions("light")}
                value={state.shown.lightTheme}
                onChange={(lightTheme) => set({ lightTheme })}
              />
            </Row>
            <Row title="Dark theme" description="Used when the interface is dark.">
              <Select
                label="Dark theme"
                options={themeOptions("dark")}
                value={state.shown.darkTheme}
                onChange={(darkTheme) => set({ darkTheme })}
              />
            </Row>
            <Row
              id={ROWS.contrast}
              title="Contrast"
              description={`Text and borders, ${LIMITS.contrast[0]}–${LIMITS.contrast[1]}%. 100% is the theme as designed.`}
            >
              <Range
                label="Contrast"
                value={state.shown.contrast}
                min={LIMITS.contrast[0]}
                max={LIMITS.contrast[1]}
                format={percent}
                onPreview={(contrast) => preview({ contrast })}
                onCommit={(contrast) => set({ contrast })}
              />
            </Row>
            <Row
              title="High contrast"
              description={
                effective.highContrast
                  ? "On: contrast is at least 150% and the focus ring is heavier."
                  : "Follows your system's high-contrast setting."
              }
            >
              <Choice
                label="High contrast"
                options={[
                  { value: "system", label: "System" },
                  { value: "on", label: "On" },
                ]}
                value={state.shown.highContrast}
                onChange={(highContrast) => set({ highContrast })}
              />
            </Row>
            <Row
              id={ROWS.glass}
              title="Glass"
              description="How solid menus and panels are, 40–100%. At 100% they are opaque."
            >
              <Range
                label="Glass"
                value={state.shown.glass}
                min={LIMITS.glass[0]}
                max={LIMITS.glass[1]}
                format={percent}
                onPreview={(glass) => preview({ glass })}
                onCommit={(glass) => set({ glass })}
              />
            </Row>
            <div className="appearance-row" data-stack="false">
              <Button
                variant="ghost"
                onClick={() => {
                  store.reset(["scheme", "accent", "lightTheme", "darkTheme", "contrast", "highContrast", "glass"]);
                  say("Color settings reset.");
                }}
              >
                Reset color settings
              </Button>
            </div>
          </Section>

          <Section title="Themes" id={ROWS.themes}>
            <div className="appearance-row" data-stack="true">
              <div className="flex flex-wrap items-center gap-2">
                <span className="min-w-0 text-sm text-secondary">
                  Pick a theme for {mode} mode. Hover or focus one to preview it.
                </span>
                <div className="ml-auto flex flex-wrap gap-2">
                  <Button variant="secondary" size="sm" onClick={() => setImporting(true)}>
                    Import theme…
                  </Button>
                  <Button
                    variant="secondary"
                    size="sm"
                    aria-keyshortcuts={`${env.mac ? "Meta" : "Control"}+Alt+Shift+T`}
                    onClick={() => edit(editing ? null : (state.shown[slotOf(mode)] ?? "agent"))}
                  >
                    {editing ? "Close the editor" : "Theme editor"}
                  </Button>
                </div>
              </div>
            </div>
            <ThemeCards
              state={state}
              store={store}
              mode={mode}
              disabled={!!editing}
              say={say}
              onEdit={edit}
              onExport={setExporting}
            />
          </Section>

          {editing && editedTheme && (
            <ThemeEditor
              key={editedTheme.id + mode}
              state={state}
              store={store}
              theme={editedTheme}
              initialMode={mode}
              mod={mod}
              onClose={() => edit(null)}
              say={say}
            />
          )}

          <Section title="New session background" id={ROWS.backdrop}>
            <div className="appearance-row" data-stack="true">
              <span className="min-w-0 text-sm text-secondary">
                {effective.highContrast || effective.forcedColors
                  ? "High contrast is on, so an empty session stays plain whatever is chosen here."
                  : "What an empty session shows until its first message."}
              </span>
            </div>
            <BackdropCards
              current={state.settings.backdrop}
              choose={(backdrop, name) => {
                set({ backdrop });
                say(
                  backdrop === "none"
                    ? "New sessions have no background."
                    : `${name} is the background of new sessions.`,
                );
              }}
            />
          </Section>

          {platformContext().isDesktop && (
            <Section title="App icon" id={ROWS.appIcon}>
              <AppIconPicker
                current={state.settings.appIcon}
                choose={(appIcon, name) => {
                  set({ appIcon });
                  say(`${name} is the app icon.`);
                }}
              />
            </Section>
          )}

          <Section title="Layout and motion">
            <Row id={ROWS.chatWidth} title="Chat width" description="How wide the conversation and the composer are.">
              <Choice
                label="Chat width"
                options={[
                  { value: "comfortable", label: "Comfortable" },
                  { value: "wide", label: "Wide" },
                  { value: "full", label: "Full" },
                ]}
                value={state.shown.chatWidth}
                onChange={(chatWidth) => set({ chatWidth })}
              />
            </Row>
            <Row
              id={ROWS.htmlPreviewWidth}
              title="HTML preview width"
              description="How much space visual replies use in a conversation."
            >
              <Choice
                label="HTML preview width"
                options={[
                  { value: "chat", label: "Chat" },
                  { value: "wide", label: "Wide" },
                  { value: "full", label: "Full" },
                ]}
                value={state.shown.htmlPreviewWidth}
                onChange={(htmlPreviewWidth) => set({ htmlPreviewWidth })}
              />
            </Row>
            <Row
              id={ROWS.sharedPanelWidth}
              title="Share the panel width"
              description="The right panel keeps one width in every session, instead of one per session."
            >
              <Toggle
                label="Share the panel width"
                checked={state.shown.sharedPanelWidth}
                onChange={(sharedPanelWidth) => set({ sharedPanelWidth })}
              />
            </Row>
            <Row
              title="Reduce motion"
              description={
                effective.reducedMotion
                  ? "On: nothing animates, and panels open at once."
                  : "Follows your system's reduce-motion setting."
              }
            >
              <Choice
                label="Reduce motion"
                options={[
                  { value: "system", label: "System" },
                  { value: "on", label: "On" },
                ]}
                value={state.shown.reducedMotion}
                onChange={(reducedMotion) => set({ reducedMotion })}
              />
            </Row>
            <Fold open={advanced} onOpen={setAdvanced}>
              <Row
                id={ROWS.panelAnimation}
                title="Panel animation"
                description={
                  effective.reducedMotion
                    ? "Motion is reduced, so panels do not animate whatever this says."
                    : "How long panels take to open and close. 0 turns it off."
                }
              >
                <Range
                  label="Panel animation"
                  value={state.shown.panelAnimationMs}
                  min={LIMITS.panelAnimationMs[0]}
                  max={LIMITS.panelAnimationMs[1]}
                  step={10}
                  format={ms}
                  onPreview={(panelAnimationMs) => preview({ panelAnimationMs })}
                  onCommit={(panelAnimationMs) => set({ panelAnimationMs })}
                />
              </Row>
              <div className="appearance-row" data-stack="true">
                <div
                  className="appearance-stage"
                  data-open={demoOpen ? "true" : "false"}
                  data-testid="panel-demo"
                  aria-hidden="true"
                >
                  <div className="appearance-panel-demo" />
                </div>
                <div className="flex gap-2">
                  <Button variant="secondary" size="sm" onClick={() => setDemoOpen(!demoOpen)}>
                    Preview the animation
                  </Button>
                </div>
              </div>
              <Row
                id={ROWS.environmentIdentification}
                title="Mark environments"
                description="How a session shows which environment it runs in."
              >
                <Choice
                  label="Mark environments"
                  options={[
                    { value: "artwork", label: "Artwork" },
                    { value: "pill", label: "Pill" },
                    { value: "none", label: "None" },
                  ]}
                  value={state.shown.environmentIdentification}
                  onChange={(environmentIdentification) => set({ environmentIdentification })}
                />
              </Row>
              <Row
                id={ROWS.composerContext}
                title="Composer context"
                description="Keep branch and worktree controls below the composer after a thread starts."
              >
                <Toggle
                  label="Keep composer context visible in active threads"
                  checked={state.shown.persistComposerContextStrip}
                  onChange={(persistComposerContextStrip) => set({ persistComposerContextStrip })}
                />
              </Row>
            </Fold>
            <div className="appearance-row">
              <Button
                variant="ghost"
                onClick={() => {
                  store.reset([
                    "chatWidth",
                    "htmlPreviewWidth",
                    "sharedPanelWidth",
                    "persistComposerContextStrip",
                    "environmentIdentification",
                    "reducedMotion",
                    "panelAnimationMs",
                  ]);
                  say("Layout and motion reset.");
                }}
              >
                Reset layout and motion
              </Button>
            </div>
          </Section>

          <Typography state={state} store={store} mac={env.mac} say={say} target={target} />
        </div>
      </div>

      {importing && (
        <ImportDialog state={state} store={store} mode={mode} onClose={() => setImporting(false)} say={say} />
      )}
      {exporting && <ExportDialog theme={exporting} onClose={() => setExporting(null)} say={say} />}
    </section>
  );
}

function Typography({
  state,
  store,
  mac,
  say,
  target,
}: {
  state: ReturnType<typeof useAppearance>;
  store: ReturnType<typeof appearanceStore>;
  mac: boolean;
  say: (text: string) => void;
  target: string;
}) {
  const s = state.shown;
  const set = (patch: Partial<Settings>) => store.update(patch);
  const preview = (patch: Partial<Settings>) => store.preview(patch);
  // The composer's and the terminal's rows are asked for by name too: they are drawn at once, and the setting they
  // need is turned on and saved, since the terminal reads it and a font set without it would change nothing.
  const asked = revealOf(target);
  const separate = s.separateFonts || asked.separateFonts;
  useEffect(() => {
    if (asked.separateFonts && !store.getState().settings.separateFonts) store.update({ separateFonts: true });
  }, [asked.separateFonts, store]);
  const [advanced, setAdvanced] = useFold(s.separateFonts || asked.fold === "typography");
  const sizeRow = (
    title: string,
    key: "fontSizeInterface" | "fontSizePrompt" | "fontSizeCode" | "fontSizeTerminal",
    description: string,
    sample: string,
    kind: "interface" | "prompt" | "code" | "terminal",
    family?: {
      key: "fontFamilySans" | "fontFamilyComposer" | "fontFamilyCode" | "fontFamilyTerminal";
      suggestions: string[];
    },
  ) => (
    <div className="appearance-row" id={ROWS[`${kind}Font`]} data-stack="true" data-testid={`type-${kind}`}>
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="appearance-row-text">
          <span>{title}</span>
          <span>{description}</span>
        </div>
        <div className="appearance-control">
          <Range
            label={`${title} size`}
            value={s[key]}
            min={LIMITS[key][0]}
            max={LIMITS[key][1]}
            format={px}
            onPreview={(value) => preview({ [key]: value })}
            onCommit={(value) => set({ [key]: value })}
          />
        </div>
      </div>
      {family && (
        <FontField
          label={`${title} font family`}
          value={s[family.key]}
          placeholder="Default"
          suggestions={family.suggestions}
          onPreview={(text) => preview({ [family.key]: text })}
          onCommit={(text) => set({ [family.key]: text })}
          onCancel={() => store.preview(null)}
        />
      )}
      <div className="appearance-sample" data-kind={kind} data-testid={`sample-${kind}`}>
        {sample}
      </div>
    </div>
  );
  return (
    <Section title="Typography">
      {sizeRow(
        "Interface",
        "fontSizeInterface",
        "Text of the window, 12–20 px.",
        "Sessions, projects and settings read at this size. The quick brown fox.",
        "interface",
        { key: "fontFamilySans", suggestions: SANS },
      )}
      {sizeRow(
        "Code",
        "fontSizeCode",
        "Code blocks, files and diffs, 10–18 px.",
        "const answer = 42; // diff and editor text\nfunction add(a, b) { return a + b }",
        "code",
        { key: "fontFamilyCode", suggestions: MONO },
      )}
      <Fold open={advanced} onOpen={setAdvanced}>
        <Row
          id={ROWS.separateFonts}
          title="Separate fonts"
          description="Give the composer and the terminal fonts of their own. Off, the composer uses the interface font and the terminal uses the code font, or the one of your Ghostty config while the code font is the default."
        >
          <Toggle label="Separate fonts" checked={separate} onChange={(separateFonts) => set({ separateFonts })} />
        </Row>
        {separate && (
          <>
            {sizeRow(
              "Composer",
              "fontSizePrompt",
              "The prompt you type, 12–20 px.",
              "Explain why the build fails on Windows.",
              "prompt",
              { key: "fontFamilyComposer", suggestions: SANS },
            )}
            {sizeRow("Terminal", "fontSizeTerminal", "The terminal, 8–20 px.", "$ agent --resume\nready", "terminal", {
              key: "fontFamilyTerminal",
              suggestions: MONO,
            })}
          </>
        )}
        {mac && (
          <Row
            id={ROWS.fontSmoothing}
            title="Font smoothing"
            description="Antialiased text, as macOS draws light text on dark. Applies on macOS only."
          >
            <Toggle
              label="Font smoothing"
              checked={s.fontSmoothing}
              onChange={(fontSmoothing) => set({ fontSmoothing })}
            />
          </Row>
        )}
      </Fold>
      <div className="appearance-row">
        <Button
          variant="ghost"
          onClick={() => {
            store.reset([
              "fontSizeInterface",
              "fontSizePrompt",
              "fontSizeCode",
              "fontSizeTerminal",
              "fontFamilySans",
              "fontFamilyComposer",
              "fontFamilyCode",
              "fontFamilyTerminal",
              "separateFonts",
              "fontSmoothing",
            ]);
            say("Typography reset.");
          }}
        >
          Reset typography
        </Button>
        <span className="text-xs text-secondary">
          Defaults: {DEFAULT_SETTINGS.fontSizeInterface} / {DEFAULT_SETTINGS.fontSizeCode} px.
        </span>
      </div>
    </Section>
  );
}
