// Themes on the appearance page (T3-145): import and export, and the editor of a palette and of a theme's CSS.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useMemo, useRef, useState } from "react";
import { notify } from "./add-project-toasts";
import { Choice, ColorField } from "./appearance-controls";
import { REMOVED_LABEL, sanitizeCss } from "./appearance-css";
import { inspect, type Picked } from "./appearance-inspector";
import type { AppearanceStore, State } from "./appearance-store";
import { slotOf } from "./appearance-theme-cards";
import {
  KIT_TOKENS,
  exportTheme,
  isThemeColor,
  paletteFor,
  parseThemeImport,
  supportsMode,
  type Mode,
  type Palette,
  type Theme,
} from "./appearance-themes";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import { OpenVsxPanel } from "./open-vsx-panel";
import { SettingsGroup, SettingsRow } from "./settings-layout";

const MODES = ["light", "dark"] as const;
const PARTS: Record<Picked["tokens"][number]["part"], string> = {
  text: msg("text"),
  background: msg("background"),
  border: msg("border"),
};

// ---- import ----------------------------------------------------------------------------------------------------

export function ImportDialog({ state, store, onClose }: { state: State; store: AppearanceStore; onClose: () => void }) {
  const t = useTranslation();
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const [notes, setNotes] = useState<string[]>([]);
  const [use, setUse] = useState(true);
  const [over, setOver] = useState(false);
  // The file the text was read from: its name is the name of a theme that brings none, while the text is still its.
  const [from, setFrom] = useState<{ name: string; text: string } | null>(null);
  const file = useRef<HTMLInputElement>(null);

  const read = async (chosen: File | undefined) => {
    if (!chosen) return;
    if (chosen.size > 512 * 1024) {
      setError(t("The file is larger than 512 KiB."));
      return;
    }
    try {
      const read = await chosen.text();
      setText(read);
      setFrom({ name: chosen.name, text: read });
      setError("");
    } catch {
      setError(t("Could not read that file. Paste the JSON below instead."));
    }
  };
  const run = () => {
    const parsed = parseThemeImport(
      text,
      [...state.published, ...state.themes],
      from?.text === text ? from.name : undefined,
    );
    if (!parsed.ok) {
      setError(parsed.error);
      setNotes([]);
      return;
    }
    install(parsed.themes, parsed.notes);
  };
  const install = (themes: Theme[], messages: string[] = []) => {
    const added = store.addThemes(themes);
    if (!added.ok) {
      setError(added.error);
      return;
    }
    const theme = themes[0]!;
    const modes = MODES.filter((mode) => supportsMode(theme, mode));
    if (use) store.update(Object.fromEntries(modes.map((mode) => [slotOf(mode), theme.id])));
    const place =
      modes.length > 1
        ? t("It’s now active.")
        : modes[0] === "light"
          ? t("It’s now your light theme.")
          : t("It’s now your dark theme.");
    notify({
      type: "success",
      title: t("{label} added", { label: theme.name }),
      description: use ? place : undefined,
    });
    if (messages.length) setNotes(messages);
    else onClose();
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup size="lg">
        <DialogHeader
          title={t("Add a theme")}
          description={t(
            "Paste or choose a theme from Agent, T3 Code or VS Code (JSON, comments allowed), or a Ghostty theme. Colors must be literal; nothing in the file is run.",
          )}
        />
        <DialogBody>
          <div className="flex flex-col gap-4">
            <OpenVsxPanel existing={[...state.published, ...state.themes]} install={install} />
            <div className="flex items-center gap-3 text-[0.6875rem] leading-4 tracking-wider text-muted uppercase before:h-px before:flex-1 before:bg-border after:h-px after:flex-1 after:bg-border">
              {t("or import a file")}
            </div>
            <div
              data-over={over ? "" : undefined}
              className="flex flex-wrap items-center justify-between gap-3 rounded-panel border border-dashed border-border/80 bg-surface-muted/20 p-3 transition-colors data-over:border-accent data-over:bg-accent/10"
              onDragOver={(event) => {
                event.preventDefault();
                setOver(true);
              }}
              onDragLeave={(event) => {
                if (!event.currentTarget.contains(event.relatedTarget as Node | null)) setOver(false);
              }}
              onDrop={(event) => {
                event.preventDefault();
                setOver(false);
                void read(event.dataTransfer.files[0]);
              }}
            >
              <div className="min-w-0">
                <p className="text-sm font-medium">{t("Theme file")}</p>
                <p className="truncate text-xs text-muted">
                  {from?.name ?? t("Drop an Agent, T3 Code, VS Code or Ghostty theme")}
                </p>
              </div>
              <input
                ref={file}
                type="file"
                className="sr-only"
                aria-label={t("Theme file")}
                onChange={(event) => void read(event.target.files?.[0])}
              />
              <Button variant="secondary" size="sm" onClick={() => file.current?.click()}>
                <Icon name="download" className="size-4" />
                {t("Choose files")}
              </Button>
            </div>
            <Textarea
              label={t("Theme JSON")}
              value={text}
              rows={8}
              spellCheck={false}
              placeholder={
                '{\n  "version": 1,\n  "name": "Rosewood",\n  "appearance": "light",\n  "colors": { ... }\n}'
              }
              className="font-mono text-xs leading-5"
              onChange={(event) => {
                setText(event.target.value);
                setError("");
                setNotes([]);
              }}
            />
            {error && (
              <p role="alert" className="text-sm text-danger">
                {error}
              </p>
            )}
            {notes.length > 0 && (
              <div role="status" className="text-sm text-secondary">
                <p className="font-medium text-foreground">{t("Imported, with notes:")}</p>
                <ul className="list-disc pl-5">
                  {notes.map((note) => (
                    <li key={note}>{note}</li>
                  ))}
                </ul>
              </div>
            )}
            <div className="flex items-center justify-end gap-2">
              <label className="me-auto flex items-center gap-2 text-sm">
                <Switch aria-label={t("Use it right away")} checked={use} onCheckedChange={setUse} />
                {t("Use it right away")}
              </label>
              <Button variant="ghost" onClick={onClose}>
                {notes.length ? t("Done") : t("Cancel")}
              </Button>
              {!notes.length && (
                <Button onClick={run} disabled={!text.trim()}>
                  <Icon name="plus" className="size-4" />
                  {t("Add theme")}
                </Button>
              )}
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

// ---- export ----------------------------------------------------------------------------------------------------

export function ExportDialog({
  theme,
  onClose,
  say,
}: {
  theme: Theme;
  onClose: () => void;
  say: (text: string) => void;
}) {
  const t = useTranslation();
  const text = useMemo(() => exportTheme(theme), [theme]);
  const [problem, setProblem] = useState("");
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      setProblem("");
      say(t("Copied {label} as JSON.", { label: theme.name }));
    } catch {
      setProblem(t("The clipboard refused the copy. Select the text and copy it by hand."));
    }
  };
  const download = async () => {
    try {
      const name = await invoke<string | null>("save_text_file", { name: `${theme.id}.json`, text });
      if (name === null) return;
      setProblem("");
      say(t("Saved {name}.", { name }));
    } catch {
      setProblem(t("The file could not be saved. Copy the text instead."));
    }
  };
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup size="lg">
        <DialogHeader
          title={t("Export {label}", { label: theme.name })}
          description={t("A theme file that Agent imports back as the same theme.")}
        />
        <DialogBody>
          <div className="flex flex-col gap-3">
            <Textarea
              label={t("Theme JSON")}
              value={text}
              readOnly
              rows={12}
              spellCheck={false}
              className="font-mono text-xs"
              onFocus={(event) => event.currentTarget.select()}
            />
            {problem && (
              <p role="alert" className="text-sm text-danger">
                {problem}
              </p>
            )}
            <div className="flex justify-end gap-2">
              <Button variant="secondary" onClick={onClose}>
                {t("Close")}
              </Button>
              <Button variant="secondary" onClick={() => void download()}>
                {t("Download")}
              </Button>
              <Button onClick={() => void copy()}>{t("Copy JSON")}</Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

// ---- the editor ------------------------------------------------------------------------------------------------

export function ThemeEditor({
  state,
  store,
  theme,
  initialMode,
  mod,
  onClose,
  say,
}: {
  state: State;
  store: AppearanceStore;
  theme: Theme;
  initialMode: Mode;
  /** How the shortcut modifier reads on this system, for the rescue hint. */
  mod: string;
  onClose: () => void;
  say: (text: string) => void;
}) {
  const t = useTranslation();
  // Neither a built-in nor a published theme changes here: what is saved is a copy.
  const shared = theme.builtin || theme.published;
  const modes = MODES.filter((mode) => supportsMode(theme, mode));
  const [mode, setMode] = useState<Mode>(modes.includes(initialMode) ? initialMode : modes[0]!);
  const saved = paletteFor(theme, mode);
  const [draft, setDraft] = useState<Palette>({ ...saved });
  const [name, setName] = useState(theme.name);
  const [cssDraft, setCssDraft] = useState(theme.css ?? "");
  const [error, setError] = useState("");
  const [picking, setPicking] = useState(false);
  const [picked, setPicked] = useState<Picked | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  // What each token paints before this edit changes it, read off the interface as it is when the editor opens:
  // the placeholder of an empty field, so "inherited" says which color it is.
  const [inherited] = useState(() => {
    const style = getComputedStyle(document.documentElement);
    return Object.fromEntries(KIT_TOKENS.map(([token, variable]) => [token, style.getPropertyValue(variable).trim()]));
  });
  const slot = slotOf(mode);

  // The editor shows what it edits: the theme in its slot, with the colors typed so far.
  const valid = useMemo(
    () => Object.fromEntries(Object.entries(draft).filter(([, value]) => isThemeColor(value))),
    [draft],
  );
  useEffect(() => {
    store.previewEdit(theme.id, mode, valid);
    store.preview({ [slot]: theme.id });
  }, [store, theme.id, mode, valid, slot]);
  useEffect(
    () => () => {
      store.previewEdit(null);
      store.preview(null);
    },
    [store],
  );
  useEffect(() => heading.current?.focus(), []);

  // Picking: the next click anywhere names the tokens that paint it, and the editor takes the user to them.
  useEffect(() => {
    if (!picking) return;
    // Only the button that cancels keeps its press: every other control is a thing to point at.
    const onPointer = (event: MouseEvent) => {
      const target = event.target as Element | null;
      if (!target || target.closest("[data-pick-toggle]")) return;
      event.preventDefault();
      event.stopPropagation();
      if (event.type !== "click") return;
      setPicked(inspect(target));
      setPicking(false);
    };
    const onKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        setPicking(false);
      }
    };
    // index.css takes the backdrop of the page away meanwhile.
    document.documentElement.dataset.picking = "";
    const presses = ["pointerdown", "mousedown", "click"] as const;
    for (const press of presses) document.addEventListener(press, onPointer, true);
    document.addEventListener("keydown", onKey, true);
    return () => {
      delete document.documentElement.dataset.picking;
      for (const press of presses) document.removeEventListener(press, onPointer, true);
      document.removeEventListener("keydown", onKey, true);
    };
  }, [picking]);

  const changed = JSON.stringify(draft) !== JSON.stringify(saved);
  const renamed = !shared && name.trim() !== theme.name;
  const anyInvalid = Object.values(draft).some((value) => value !== "" && !isThemeColor(value));
  const cleaned = useMemo(() => sanitizeCss(cssDraft), [cssDraft]);
  const pickedTokens = new Set(picked?.tokens.map((item) => item.token));

  const switchMode = (next: Mode) => {
    setMode(next);
    setDraft({ ...paletteFor(theme, next) });
  };
  const save = () => {
    const palette = Object.fromEntries(Object.entries(draft).filter(([, value]) => value !== ""));
    const named = renamed ? store.rename(theme.id, name) : ({ ok: true } as const);
    const result = named.ok ? store.saveEdit(theme.id, mode, palette, true) : named;
    if (!result.ok) {
      setError(result.error);
      return;
    }
    say(t("Saved {name}.", { name: name.trim() }));
    onClose();
  };
  const saveCss = () => {
    const result = store.saveCss(theme.id, cssDraft);
    if (!result.ok) {
      setError(result.error);
      return;
    }
    setError("");
    setCssDraft(sanitizeCss(cssDraft).css);
    say(
      state.settings.allowCustomCss
        ? t("CSS saved, {count} items left out.", { count: result.removed })
        : t("CSS saved, {count} items left out. It is off until you allow custom CSS.", { count: result.removed }),
    );
  };

  return (
    <div role="group" aria-labelledby="theme-editor" data-testid="theme-editor" className="animate-rise">
      <SettingsGroup>
        <div className="settings-block flex flex-col gap-2">
          <div className="flex flex-wrap items-center gap-3">
            <h3 id="theme-editor" ref={heading} tabIndex={-1} className="text-sm font-medium outline-none">
              {shared ? t("Create theme from {label}", { label: theme.name }) : t("Edit theme")}
            </h3>
            {modes.length > 1 && (
              <Choice
                label={t("Theme appearance")}
                options={modes.map((value) => ({ value, label: value === "dark" ? t("Dark") : t("Light") }))}
                value={mode}
                onChange={switchMode}
              />
            )}
            <div className="ml-auto flex gap-2">
              <Button
                variant="secondary"
                size="sm"
                aria-pressed={picking}
                data-pick-toggle=""
                onClick={() => setPicking(!picking)}
              >
                {picking ? t("Select an element · Esc to cancel") : t("Pick a color from the app")}
              </Button>
            </div>
          </div>
          <p className="text-xs text-muted">
            {theme.builtin && t("Saving makes a copy of your own; the built-in theme stays as it is.")}
            {theme.published && t("Saving makes a copy of your own; the published theme stays as it is.")}{" "}
            {t(
              "Colors show on the interface as you type. Literal colors only: #rrggbb, rgb(), oklch(), color-mix() of those, or ACCENT for the system accent.",
            )}
          </p>
          {picked && (
            <p role="status" className="text-sm">
              <strong>{picked.element}</strong>:{" "}
              {picked.tokens.length
                ? picked.tokens
                    .map(
                      (item) =>
                        `${t(KIT_TOKENS.find(([token]) => token === item.token)?.[2] ?? item.token)} (${t(PARTS[item.part])})`,
                    )
                    .join(", ")
                : t("painted by no token of the theme.")}
            </p>
          )}
          {!shared && (
            <Input
              label={t("Theme name")}
              value={name}
              maxLength={60}
              onChange={(event) => setName(event.target.value)}
            />
          )}
        </div>
        <div
          className="appearance-tokens"
          role="group"
          aria-label={`${mode === "dark" ? t("Dark") : t("Light")}: ${t("Colors")}`}
        >
          {KIT_TOKENS.map(([token, , label]) => (
            <ColorField
              key={token}
              token={token}
              label={t(label)}
              value={draft[token] ?? ""}
              inherited={inherited[token] ?? ""}
              picked={pickedTokens.has(token)}
              onChange={(value) => setDraft((current) => ({ ...current, [token]: value }))}
            />
          ))}
        </div>
        <div className="settings-block flex flex-wrap items-center justify-end gap-2">
          {error && (
            <p role="alert" className="mr-auto text-sm text-danger">
              {error}
            </p>
          )}
          <Button variant="secondary" size="sm" onClick={() => setDraft({ ...saved })} disabled={!changed}>
            {t("Reset to saved")}
          </Button>
          <Button variant="secondary" size="sm" onClick={onClose}>
            {t("Cancel")}
          </Button>
          <Button size="sm" onClick={save} disabled={anyInvalid || (!changed && !shared && !renamed)}>
            {shared ? t("Create theme") : t("Save changes")}
          </Button>
        </div>
        <SettingsRow
          title={t("Custom CSS")}
          description={t(
            "Off until you allow it. It cannot load anything from outside the app or change window dragging, and all of it is paused while Agent asks you something: an approval, a question, a secret or a dialog. If the interface becomes hard to use, press {shortcut} to turn it off.",
            { shortcut: `${mod}+Alt+A` },
          )}
          control={
            <Switch
              aria-label={t("Allow custom CSS")}
              checked={state.settings.allowCustomCss}
              onCheckedChange={(on) => store.update({ allowCustomCss: on })}
            />
          }
        >
          {/* Shown by appearance.css while the switch of the applied CSS says it is paused. */}
          <p className="appearance-css-paused text-xs text-muted">
            {t(
              "Custom CSS is paused while Agent is asking you something. It comes back when the approval, question or dialog is closed.",
            )}
          </p>
          {shared ? (
            <p className="text-xs text-muted">
              {theme.published
                ? t("The CSS of a published theme is in its file. Save a copy of the colors, then edit the copy.")
                : t(
                    "A built-in theme has no CSS of its own. Save a copy of the colors, then edit the copy to add CSS.",
                  )}
            </p>
          ) : (
            <div className="flex flex-col gap-2">
              <Textarea
                label={t("CSS of this theme")}
                className="appearance-css"
                value={cssDraft}
                rows={8}
                spellCheck={false}
                placeholder={'[data-slot="button"] { border-radius: 2px; }'}
                onChange={(event) => setCssDraft(event.target.value)}
                description={
                  cleaned.removed.length
                    ? t("{count} items will be left out.", { count: cleaned.removed.length })
                    : cssDraft
                      ? t("Nothing will be left out.")
                      : t("Selectors such as :root[data-theme=dark] and [data-slot=…] work.")
                }
              />
              {cleaned.removed.length > 0 && (
                <ul aria-label={t("Left out of the CSS")} className="list-disc pl-5 text-xs text-muted">
                  {cleaned.removed.slice(0, 12).map((item, index) => (
                    <li key={index}>
                      {t(REMOVED_LABEL[item.reason])}
                      {item.text ? `: ${item.text}` : ""}
                    </li>
                  ))}
                </ul>
              )}
              <div className="flex gap-2">
                <Button variant="secondary" size="sm" onClick={saveCss}>
                  {t("Save CSS")}
                </Button>
                {!state.settings.allowCustomCss && cssDraft && (
                  <span className="self-center text-xs text-muted">
                    {t("Saved CSS stays off until custom CSS is allowed.")}
                  </span>
                )}
              </div>
            </div>
          )}
        </SettingsRow>
      </SettingsGroup>
    </div>
  );
}
