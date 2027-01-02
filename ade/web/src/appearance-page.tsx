// Settings → Appearance: the color scheme, the themes, what only ADE has (accent color, new session background, app
// icon), then the interface and typography rows. Every control previews as it moves and commits as one undo step; the
// state is appearance-store.ts. A row a link or a settings search result can ask for carries its id in `ROWS`.
import { Button } from "@rokartur/ui/button";
import { useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from "react";
import { notify } from "./add-project-toasts";
import { appearanceStore, THEME_EDITOR, useAppearance } from "./appearance";
import { readEnv } from "./appearance-apply";
import { BackdropCards } from "./appearance-backdrops";
import { AccentPicker, AppIconRow } from "./appearance-icons";
import { InterfaceSettings } from "./appearance-interface";
import { DEFAULT_SETTINGS, ROWS, resolveEffective, type Settings } from "./appearance-model";
import { knownThemes } from "./appearance-store";
import { SchemeTiles, slotOf, ThemeCards } from "./appearance-theme-cards";
import { ExportDialog, ImportDialog, ThemeEditor } from "./appearance-themes-panel";
import type { Theme } from "./appearance-themes";
import { Typography } from "./appearance-typography";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { platformContext } from "./keys-context";
import { SettingResetButton, SettingsGroup, SettingsRow, SettingsSection } from "./settings-layout";

/** What keeps Escape while it is open: the page's own dialogs close on it. */
const DIALOG = '[role="dialog"]:not(.page-modal), [role="alertdialog"]';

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
  embedded = false,
}: {
  close: () => void;
  /** The row a link or a settings search result asked for, by its id in `ROWS`, or "theme-editor"; empty for none. */
  target?: string;
  /** Inside Settings, which has the title and the way out. */
  embedded?: boolean;
}) {
  const t = useTranslation();
  const store = appearanceStore();
  const state = useAppearance();
  const env = readEnv();
  const effective = resolveEffective(state.shown, env);
  const { mode } = effective;
  const [editing, setEditing] = useState<string | null>(null);
  const [importing, setImporting] = useState(false);
  const [exporting, setExporting] = useState<Theme | null>(null);
  const [message, setMessage] = useState("");
  const page = useRef<HTMLElement>(null);
  const opener = useRef<HTMLElement | null>(null);
  const wasEditing = useRef(false);

  const themes = knownThemes(state);
  const editedTheme = themes.find((theme) => theme.id === editing);

  useEffect(() => page.current?.focus({ preventScroll: true }), []);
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
  // the page's any more: the focus goes back to what opened the editor, or to the page when that is gone too.
  useLayoutEffect(() => {
    const closed = wasEditing.current && !editing;
    wasEditing.current = !!editing;
    if (!closed || (document.activeElement && document.activeElement !== document.body)) return;
    (opener.current?.isConnected ? opener.current : page.current)?.focus({ preventScroll: true });
  }, [editing]);

  // Escape leaves the editor first, then the page, and is marked as taken: nothing else acts on the same press.
  const leave = (event: { preventDefault: () => void }) => {
    event.preventDefault();
    if (editing) edit(null);
    else close();
  };

  const change = (redo: boolean) => {
    if (redo) store.redo();
    else store.undo();
    setMessage(redo ? t("Redone.") : t("Undone."));
  };
  const onKey = useEffectEvent((event: KeyboardEvent) => {
    if (event.isComposing || event.getModifierState("AltGraph")) return;
    const modifier = env.mac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
    if (!modifier || event.altKey) return;
    const redo = event.code === "KeyY" && !env.mac;
    if ((event.code !== "KeyZ" && !redo) || editable(event.target)) return;
    event.preventDefault();
    change(redo || event.shiftKey);
  });
  // A theme's CSS can hide what has the focus, and the focus is then on nothing. Escape still leaves: it is heard on
  // the root element, ahead of the keys the window hears on the document, which are for the thread under this page.
  const onUnfocusedKey = useEffectEvent((event: KeyboardEvent) => {
    if (leaves(event) && (event.target === document.body || event.target === document.documentElement)) leave(event);
  });
  const openEditor = () => edit(state.shown[slotOf(mode)] ?? "agent");
  const onThemeEditor = useEffectEvent((event: Event) => {
    event.preventDefault();
    if (editing) edit(null);
    else openEditor();
  });
  useEffect(() => {
    const root = document.documentElement;
    const onRootKey = (event: KeyboardEvent) => onUnfocusedKey(event);
    const onWindowKey = (event: KeyboardEvent) => onKey(event);
    const onEditor = (event: Event) => onThemeEditor(event);
    root.addEventListener("keydown", onRootKey);
    window.addEventListener("keydown", onWindowKey);
    window.addEventListener(THEME_EDITOR, onEditor);
    return () => {
      root.removeEventListener("keydown", onRootKey);
      window.removeEventListener("keydown", onWindowKey);
      window.removeEventListener(THEME_EDITOR, onEditor);
    };
  }, []);
  const onTarget = useEffectEvent(() => {
    if (target === "theme-editor") openEditor();
  });
  useEffect(() => onTarget(), [target]);

  /** Agent's own theme and the published ones are copied by the first change in the editor, a theme of the user now. */
  const copy = (theme: Theme) => {
    if (theme.builtin || theme.published) {
      edit(theme.id);
      return;
    }
    const copied = store.duplicate(theme.id);
    if (copied.ok) edit(copied.id);
    else notify({ type: "error", title: copied.error });
  };

  const reset = (key: keyof Settings, label: string) =>
    state.settings[key] !== DEFAULT_SETTINGS[key] && (
      <SettingResetButton label={label} onReset={() => store.reset([key])} />
    );

  return (
    <section
      ref={page}
      tabIndex={-1}
      aria-label={t("Appearance")}
      className="appearance-page flex flex-col gap-8 outline-none"
      onKeyDown={(event) => {
        if (leaves(event.nativeEvent)) leave(event);
      }}
    >
      {!embedded && (
        <header className="flex items-center justify-between gap-2">
          <h1 className="text-lg font-medium">{t("Appearance")}</h1>
          <Button variant="ghost" onClick={close}>
            {t("Done")}
          </Button>
        </header>
      )}
      <p role="status" className="sr-only">
        {message}
      </p>
      {state.saveError && (
        <p role="alert" className="text-sm text-danger">
          {state.saveError}
        </p>
      )}
      {state.status === "damaged" && (
        <p role="status" className="text-sm text-secondary">
          {t("The saved appearance could not be read, so the defaults are shown. The next change replaces it.")}
        </p>
      )}

      <SettingsSection id={ROWS.scheme} title={t("Color scheme")}>
        <SchemeTiles settings={state.shown} themes={themes} choose={(scheme) => store.update({ scheme })} />
      </SettingsSection>

      <SettingsSection
        id={ROWS.themes}
        title={t("Themes")}
        headerAction={
          <div className="flex gap-1.5">
            <Button
              size="sm"
              variant="secondary"
              className="pointer-fine:min-h-6! px-2 text-xs"
              onClick={() => copy(themes.find((theme) => theme.id === state.shown[slotOf(mode)]) ?? themes[0]!)}
            >
              <Icon name="paintbrush" className="size-3.5" />
              {t("Create theme")}
            </Button>
            <Button
              size="sm"
              variant="secondary"
              className="pointer-fine:min-h-6! px-2 text-xs"
              onClick={() => setImporting(true)}
            >
              <Icon name="plus" className="size-3.5" />
              {t("Add theme")}
            </Button>
          </div>
        }
      >
        <ThemeCards state={state} store={store} onCopy={copy} onEdit={edit} onExport={setExporting} />
        {editedTheme && (
          <ThemeEditor
            key={editedTheme.id + mode}
            state={state}
            store={store}
            theme={editedTheme}
            initialMode={mode}
            mod={env.mac ? "⌘" : "Ctrl"}
            onClose={() => edit(null)}
            say={setMessage}
          />
        )}
      </SettingsSection>

      <SettingsSection id="personalize" title={t("Personalize")}>
        <SettingsGroup>
          <SettingsRow
            id={ROWS.accent}
            title={t("Accent color")}
            description={t("Color buttons, switches, links, and selected text.")}
            reset={reset("accent", t("Reset accent color to default"))}
            control={
              <AccentPicker
                current={state.settings.accent}
                choose={(accent, name) => {
                  store.update({ accent });
                  setMessage(t("{name} is the accent color.", { name }));
                }}
              />
            }
          />
          <SettingsRow
            id={ROWS.backdrop}
            title={t("New thread background")}
            description={
              effective.highContrast || effective.forcedColors
                ? t("High contrast is on, so an empty thread stays plain whatever is chosen here.")
                : t("What an empty thread shows until its first message.")
            }
            reset={reset("backdrop", t("Reset new thread background to default"))}
          >
            <BackdropCards
              current={state.settings.backdrop}
              choose={(backdrop, name) => {
                store.update({ backdrop });
                setMessage(
                  backdrop === "none"
                    ? t("New threads have no background.")
                    : t("{name} is the background of new threads.", { name }),
                );
              }}
            />
          </SettingsRow>
          {platformContext().isDesktop && (
            <AppIconRow
              current={state.settings.appIcon}
              reset={reset("appIcon", t("Reset app icon to default"))}
              choose={(appIcon, name) => {
                store.update({ appIcon });
                setMessage(t("{name} is the app icon.", { name }));
              }}
            />
          )}
        </SettingsGroup>
      </SettingsSection>

      <InterfaceSettings shown={state.shown} effective={effective} store={store} threads={embedded} />
      <Typography shown={state.shown} store={store} mac={env.mac} target={target} threads={embedded} />

      {importing && <ImportDialog state={state} store={store} onClose={() => setImporting(false)} />}
      {exporting && <ExportDialog theme={exporting} onClose={() => setExporting(null)} say={setMessage} />}
    </section>
  );
}
