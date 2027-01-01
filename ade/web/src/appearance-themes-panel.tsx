// Themes on the appearance page (T3-145): the cards, import and export, and the editor of a palette and of a theme's CSS.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { Textarea } from "@rokartur/ui/textarea";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { OpenVsxPanel } from "./open-vsx-panel";
import { ColorField, Choice, Ring, Row, Toggle } from "./appearance-controls";
import { REMOVED_LABEL, sanitizeCss } from "./appearance-css";
import { inspect, type Picked } from "./appearance-inspector";
import { useTranslation } from "./internationalization";
import { knownThemes, type AppearanceStore, type State } from "./appearance-store";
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

export const slotOf = (mode: Mode) => (mode === "dark" ? "darkTheme" : "lightTheme");

// What the shipped theme looks like, for its card: the same colors window.css gives it.
const SHIPPED: Record<Mode, Palette> = {
  light: {
    background: "oklch(0.992 0 0)",
    foreground: "oklch(0.21 0.006 285.885)",
    "primary.background": "oklch(0.488 0.217 264)",
  },
  dark: { background: "black", foreground: "oklch(0.97 0 0)", "primary.background": "oklch(0.571 0.21 264)" },
};

function Swatch({ theme, mode }: { theme: Theme; mode: Mode }) {
  const palette = theme.id === "agent" ? SHIPPED[mode] : paletteFor(theme, mode);
  const colors = [
    palette.background,
    palette.foreground,
    palette["primary.background"],
    palette["danger.background"],
    palette["success.background"],
  ];
  return (
    <span className="appearance-swatch" aria-hidden="true">
      {colors.map((color, index) => (
        <span
          key={index}
          style={{ background: color ? (color.startsWith("ACCENT") ? "var(--system-accent)" : color) : "transparent" }}
        />
      ))}
    </span>
  );
}

export function ThemeCards({
  state,
  store,
  mode,
  disabled,
  say,
  onEdit,
  onExport,
}: {
  state: State;
  store: AppearanceStore;
  mode: Mode;
  disabled: boolean;
  say: (text: string) => void;
  onEdit: (id: string) => void;
  onExport: (theme: Theme) => void;
}) {
  const slot = slotOf(mode);
  const t = useTranslation();
  const themes = knownThemes(state).filter((theme) => supportsMode(theme, mode));
  // The theme that is chosen, not the one a pointer or the focus is trying on: a card under the pointer repaints the
  // interface, and it is still not the one that is checked or the one the actions below act on.
  const current = state.settings[slot];
  const group = useRef<HTMLDivElement>(null);
  const actions = useRef<HTMLDivElement>(null);
  const [confirming, setConfirming] = useState<string | null>(null);
  const asked = useRef(false);
  const [renaming, setRenaming] = useState<{ id: string; name: string } | null>(null);
  const [problem, setProblem] = useState("");

  const move = (from: number, step: number) => {
    const buttons = group.current?.querySelectorAll<HTMLButtonElement>('[role="radio"]');
    buttons?.[(from + step + themes.length) % themes.length]?.focus();
  };
  const customSelected = [...state.published, ...state.themes].find((theme) => theme.id === current);
  // Asking whether to delete replaces the button that was pressed, and the answer replaces the question: each time
  // the focus would be left on nothing. It goes to the answer that changes nothing, then back to where it was asked
  // from, or to the theme that is in use once the one asked about is gone.
  useLayoutEffect(() => {
    const answered = asked.current && !confirming;
    asked.current = !!confirming;
    if (document.activeElement && document.activeElement !== document.body) return;
    const within = (selector: string) => actions.current?.querySelector<HTMLElement>(selector);
    if (confirming) within('[data-theme-action="keep"]')?.focus();
    else if (answered)
      (
        within('[data-theme-action="delete"]') ??
        group.current?.querySelector<HTMLElement>('[role="radio"][aria-checked="true"]')
      )?.focus();
  }, [confirming]);
  return (
    <>
      <div
        ref={group}
        className="appearance-themes"
        role="radiogroup"
        aria-label={`Theme for ${mode} mode`}
        onPointerLeave={() => !disabled && store.preview(null)}
        onBlur={(event) => {
          if (!disabled && !event.currentTarget.contains(event.relatedTarget as Node | null)) store.preview(null);
        }}
      >
        {themes.map((theme, index) => (
          <button
            key={theme.id}
            type="button"
            role="radio"
            aria-checked={theme.id === current}
            tabIndex={theme.id === current || (!themes.some((item) => item.id === current) && index === 0) ? 0 : -1}
            className="appearance-theme"
            data-theme-id={theme.id}
            // A pointer that moves over a card tries it on. One that a closing dialog leaves over a card has not
            // moved: the theme just chosen or brought in stays the one that is shown.
            onPointerMove={() => !disabled && store.preview({ [slot]: theme.id })}
            onFocus={() => !disabled && store.preview({ [slot]: theme.id })}
            onClick={() => {
              store.update({ [slot]: theme.id });
              say(`${theme.name} is the ${mode} theme.`);
            }}
            onKeyDown={(event) => {
              const step =
                event.key === "ArrowRight" || event.key === "ArrowDown"
                  ? 1
                  : event.key === "ArrowLeft" || event.key === "ArrowUp"
                    ? -1
                    : 0;
              if (!step) return;
              event.preventDefault();
              move(index, step);
            }}
          >
            {theme.id === current && <Ring group={`theme-${mode}`} />}
            <Swatch theme={theme} mode={mode} />
            <span className="appearance-row-text">
              <span>{theme.name}</span>
              <span>{theme.builtin ? "Built in" : theme.published ? t("Published") : "Yours"}</span>
            </span>
          </button>
        ))}
      </div>
      <div
        ref={actions}
        className="appearance-theme-actions"
        role="group"
        aria-label={t("Actions for {command}", {
          command: themes.find((theme) => theme.id === current)?.name ?? "the theme",
        })}
      >
        {(() => {
          const theme = themes.find((item) => item.id === current);
          if (!theme) return null;
          return (
            <>
              <Button size="sm" variant="secondary" onClick={() => onEdit(theme.id)}>
                {theme.builtin || theme.published ? "Customize…" : "Edit…"}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                onClick={() => {
                  const made = store.duplicate(theme.id);
                  setProblem(made.ok ? "" : made.error);
                  if (made.ok) say(`Duplicated ${theme.name}.`);
                }}
              >
                Duplicate
              </Button>
              <Button size="sm" variant="ghost" onClick={() => onExport(theme)}>
                Export…
              </Button>
              {!theme.builtin && !theme.published && (
                <>
                  <Button size="sm" variant="ghost" onClick={() => setRenaming({ id: theme.id, name: theme.name })}>
                    Rename…
                  </Button>
                  {confirming === theme.id ? (
                    <>
                      <Button
                        size="sm"
                        variant="secondary"
                        onClick={() => {
                          const done = store.remove(theme.id);
                          setConfirming(null);
                          say(done.ok ? `Deleted ${theme.name}. Undo brings it back.` : done.error);
                        }}
                      >
                        Delete {theme.name}
                      </Button>
                      <Button size="sm" variant="ghost" data-theme-action="keep" onClick={() => setConfirming(null)}>
                        Keep
                      </Button>
                    </>
                  ) : (
                    <Button
                      size="sm"
                      variant="ghost"
                      data-theme-action="delete"
                      onClick={() => setConfirming(theme.id)}
                    >
                      Delete…
                    </Button>
                  )}
                </>
              )}
            </>
          );
        })()}
        {problem && (
          <p role="alert" className="w-full text-sm text-danger">
            {problem}
          </p>
        )}
      </div>
      {renaming && (
        <Dialog open onOpenChange={(open) => !open && setRenaming(null)}>
          <DialogPopup size="sm">
            <DialogHeader title="Rename theme" description="Up to 48 characters. The theme keeps its id." />
            <DialogBody>
              <form
                className="flex flex-col gap-3"
                onSubmit={(event) => {
                  event.preventDefault();
                  const done = store.rename(renaming.id, renaming.name);
                  if (done.ok) {
                    say(`Renamed to ${renaming.name.trim()}.`);
                    setRenaming(null);
                  } else setProblem(done.error);
                }}
              >
                <Input
                  label={t("Name")}
                  value={renaming.name}
                  maxLength={60}
                  autoFocus
                  onChange={(event) => setRenaming({ ...renaming, name: event.target.value })}
                />
                {problem && (
                  <p role="alert" className="text-sm text-danger">
                    {problem}
                  </p>
                )}
                <div className="flex justify-end gap-2">
                  <Button variant="ghost" type="button" onClick={() => setRenaming(null)}>
                    {t("Cancel")}
                  </Button>
                  <Button type="submit">{t("Rename")}</Button>
                </div>
              </form>
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
      {state.publishedProblems.length > 0 && (
        <div className="px-4 pb-3 text-xs text-secondary">
          <p>{t("Files in the themes folder that are not used:")}</p>
          <ul className="list-disc pl-5">
            {state.publishedProblems.map((problem) => (
              <li key={problem}>{problem}</li>
            ))}
          </ul>
        </div>
      )}
      {customSelected?.css && !state.settings.allowCustomCss && (
        <p className="px-4 pb-3 text-xs text-secondary">
          This theme carries CSS that is off. Custom CSS is applied only after you allow it in the theme editor.
        </p>
      )}
      {/* Shown by appearance.css while the root element says a color of the theme was changed. */}
      <p className="appearance-legibility-note px-4 pb-3 text-xs text-secondary">
        This theme has text that could not be read on its backgrounds. Agent changed those colors as little as it takes
        to read it.
      </p>
    </>
  );
}

// ---- import ----------------------------------------------------------------------------------------------------

export function ImportDialog({
  state,
  store,
  mode,
  onClose,
  say,
}: {
  state: State;
  store: AppearanceStore;
  mode: Mode;
  onClose: () => void;
  say: (text: string) => void;
}) {
  const t = useTranslation();
  const [text, setText] = useState("");
  const [error, setError] = useState("");
  const [notes, setNotes] = useState<string[]>([]);
  const [use, setUse] = useState(true);
  // The file the text was read from: its name is the name of a theme that brings none, while the text is still its.
  const [from, setFrom] = useState<{ name: string; text: string } | null>(null);
  const file = useRef<HTMLInputElement>(null);

  const read = async (chosen: File | undefined) => {
    if (!chosen) return;
    if (chosen.size > 512 * 1024) {
      setError("The file is larger than 512 KiB.");
      return;
    }
    try {
      const read = await chosen.text();
      setText(read);
      setFrom({ name: chosen.name, text: read });
      setError("");
    } catch {
      setError("The file could not be read.");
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
    const theme = themes.find((candidate) => supportsMode(candidate, mode)) ?? themes[0]!;
    // The theme goes where it fits: the slot of its own mode, or of the mode in use when it has both.
    const target: Mode = supportsMode(theme, mode) ? mode : theme.dark ? "dark" : "light";
    if (use) store.update({ [slotOf(target)]: theme.id });
    say(
      `Imported ${theme.name}${messages.length ? ` (${messages.length} note${messages.length === 1 ? "" : "s"})` : ""}.`,
    );
    if (messages.length) setNotes(messages);
    else onClose();
  };

  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup size="lg">
        <DialogHeader
          title="Import a theme"
          description="Paste or choose a theme from Agent, T3 Code or VS Code (JSON, comments allowed), or a Ghostty theme. Colors must be literal; nothing in the file is run."
        />
        <DialogBody>
          <div className="flex flex-col gap-3">
            <OpenVsxPanel existing={[...state.published, ...state.themes]} install={install} />
            <Textarea
              label="Theme text"
              value={text}
              rows={10}
              spellCheck={false}
              className="font-mono text-xs"
              onChange={(event) => {
                setText(event.target.value);
                setError("");
                setNotes([]);
              }}
            />
            <div className="flex flex-wrap items-center gap-2">
              <input
                ref={file}
                type="file"
                className="sr-only"
                aria-label="Theme file"
                onChange={(event) => void read(event.target.files?.[0])}
              />
              <Button variant="secondary" size="sm" onClick={() => file.current?.click()}>
                Choose a file…
              </Button>
              <label className="ml-auto flex items-center gap-2 text-sm">
                <Toggle label="Use it right away" checked={use} onChange={setUse} />
                Use it right away
              </label>
            </div>
            {error && (
              <p role="alert" className="text-sm text-danger">
                {error}
              </p>
            )}
            {notes.length > 0 && (
              <div role="status" className="text-sm text-secondary">
                <p className="font-medium text-foreground">Imported, with notes:</p>
                <ul className="list-disc pl-5">
                  {notes.map((note) => (
                    <li key={note}>{note}</li>
                  ))}
                </ul>
              </div>
            )}
            <div className="flex justify-end gap-2">
              <Button variant="ghost" onClick={onClose}>
                {notes.length ? t("Done") : t("Cancel")}
              </Button>
              {!notes.length && (
                <Button onClick={run} disabled={!text.trim()}>
                  {t("Import")}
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
      say(`Copied ${theme.name} as JSON.`);
    } catch {
      setProblem("The clipboard refused the copy. Select the text and copy it by hand.");
    }
  };
  const download = async () => {
    try {
      const name = await invoke<string | null>("save_text_file", { name: `${theme.id}.json`, text });
      if (name === null) return;
      setProblem("");
      say(`Saved ${name}.`);
    } catch {
      setProblem("The file could not be saved. Copy the text instead.");
    }
  };
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup size="lg">
        <DialogHeader
          title={`Export ${theme.name}`}
          description="A theme file that Agent imports back as the same theme."
        />
        <DialogBody>
          <div className="flex flex-col gap-3">
            <Textarea
              label="Theme JSON"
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
              <Button variant="ghost" onClick={onClose}>
                {t("Close")}
              </Button>
              <Button variant="secondary" onClick={() => void download()}>
                {t("Download")}
              </Button>
              <Button onClick={() => void copy()}>Copy JSON</Button>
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
  const modes = (["light", "dark"] as const).filter((mode) => supportsMode(theme, mode));
  const [mode, setMode] = useState<Mode>(modes.includes(initialMode) ? initialMode : modes[0]!);
  const saved = paletteFor(theme, mode);
  const [draft, setDraft] = useState<Palette>({ ...saved });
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
  const anyInvalid = Object.values(draft).some((value) => value !== "" && !isThemeColor(value));
  const cleaned = useMemo(() => sanitizeCss(cssDraft), [cssDraft]);
  const customCss = !shared;
  const pickedTokens = new Set(picked?.tokens.map((item) => item.token));

  const switchMode = (next: Mode) => {
    setMode(next);
    setDraft({ ...paletteFor(theme, next) });
  };
  const save = () => {
    const palette = Object.fromEntries(Object.entries(draft).filter(([, value]) => value !== ""));
    const result = store.saveEdit(theme.id, mode, palette, true);
    if (!result.ok) {
      setError(result.error);
      return;
    }
    say(shared ? `Saved your copy of ${theme.name}.` : `Saved ${theme.name}.`);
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
      `CSS saved${result.removed ? `; ${result.removed} item${result.removed === 1 ? "" : "s"} left out` : ""}${state.settings.allowCustomCss ? "." : ", and off until you allow custom CSS."}`,
    );
  };

  return (
    <div className="appearance-card" role="group" aria-labelledby="appearance-editor-title" data-testid="theme-editor">
      <div className="appearance-row" data-stack="true">
        <div className="flex flex-wrap items-center gap-3">
          <h3 id="appearance-editor-title" ref={heading} tabIndex={-1} className="text-base font-medium outline-none">
            {shared ? `Customize ${theme.name}` : `Edit ${theme.name}`}
          </h3>
          {modes.length > 1 && (
            <Choice
              label="Palette being edited"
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
              {picking ? "Click the interface… (Esc cancels)" : "Pick from the interface"}
            </Button>
          </div>
        </div>
        <p className="text-xs text-secondary">
          {theme.builtin ? "Saving makes a copy of your own; the built-in theme stays as it is. " : ""}
          {theme.published ? `${t("Saving makes a copy of your own; the published theme stays as it is.")} ` : ""}
          Colors show on the interface as you type. Literal colors only: #rrggbb, rgb(), oklch(), color-mix() of those,
          or ACCENT for the system accent.
        </p>
        {picked && (
          <p role="status" className="text-sm">
            <strong>{picked.element}</strong>:{" "}
            {picked.tokens.length
              ? picked.tokens
                  .map(
                    (item) => `${KIT_TOKENS.find(([token]) => token === item.token)?.[2] ?? item.token} (${item.part})`,
                  )
                  .join(", ")
              : "painted by no token of the theme."}
          </p>
        )}
      </div>
      <div
        className="appearance-tokens"
        role="group"
        aria-label={`${mode === "dark" ? t("Dark") : t("Light")} palette`}
      >
        {KIT_TOKENS.map(([token, , label]) => (
          <ColorField
            key={token}
            token={token}
            label={label}
            value={draft[token] ?? ""}
            inherited={inherited[token] ?? ""}
            picked={pickedTokens.has(token)}
            onChange={(value) => setDraft((current) => ({ ...current, [token]: value }))}
          />
        ))}
      </div>
      {error && (
        <p role="alert" className="px-4 pb-2 text-sm text-danger">
          {error}
        </p>
      )}
      <div className="appearance-theme-actions" style={{ paddingTop: 4 }}>
        <Button onClick={save} disabled={anyInvalid || (!changed && !shared)}>
          Save colors
        </Button>
        <Button variant="ghost" onClick={() => setDraft({ ...saved })} disabled={!changed}>
          Reset to saved
        </Button>
        <Button variant="ghost" onClick={onClose}>
          {t("Cancel")}
        </Button>
      </div>

      <Row
        title="Custom CSS"
        description={`Off until you allow it. It cannot load anything from outside the app or change window dragging, and all of it is paused while Agent asks you something: an approval, a question, a secret or a dialog. If the interface becomes hard to use, press ${mod}+Alt+A to turn it off.`}
      >
        <Toggle
          label="Allow custom CSS"
          checked={state.settings.allowCustomCss}
          onChange={(on) => store.update({ allowCustomCss: on })}
        />
      </Row>
      <div className="appearance-row" data-stack="true">
        {/* Shown by appearance.css while the switch of the applied CSS says it is paused. */}
        <p className="appearance-css-paused text-xs text-secondary">
          Custom CSS is paused while Agent is asking you something. It comes back when the approval, question or dialog
          is closed.
        </p>
        {customCss ? (
          <>
            <Textarea
              label="CSS of this theme"
              className="appearance-css"
              value={cssDraft}
              rows={8}
              spellCheck={false}
              placeholder={'[data-slot="button"] { border-radius: 2px; }'}
              onChange={(event) => setCssDraft(event.target.value)}
              description={
                cleaned.removed.length
                  ? `${cleaned.removed.length} item${cleaned.removed.length === 1 ? "" : "s"} will be left out.`
                  : cssDraft
                    ? "Nothing will be left out."
                    : "Selectors such as :root[data-theme=dark] and [data-slot=…] work."
              }
            />
            {cleaned.removed.length > 0 && (
              <ul aria-label="Left out of the CSS" className="list-disc pl-5 text-xs text-secondary">
                {cleaned.removed.slice(0, 12).map((item, index) => (
                  <li key={index}>
                    {REMOVED_LABEL[item.reason]}
                    {item.text ? `: ${item.text}` : ""}
                  </li>
                ))}
              </ul>
            )}
            <div className="flex gap-2">
              <Button variant="secondary" size="sm" onClick={saveCss}>
                Save CSS
              </Button>
              {!state.settings.allowCustomCss && cssDraft && (
                <span className="self-center text-xs text-secondary">
                  Saved CSS stays off until custom CSS is allowed.
                </span>
              )}
            </div>
          </>
        ) : (
          <p className="text-sm text-secondary">
            {theme.published
              ? t("The CSS of a published theme is in its file. Save a copy of the colors, then edit the copy.")
              : "A built-in theme has no CSS of its own. Save a copy of the colors, then edit the copy to add CSS."}
          </p>
        )}
      </div>
    </div>
  );
}
