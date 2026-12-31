import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { Compartment, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { icons } from "virtual:icons";
import { appearanceSnapshot, subscribeAppearance } from "./appearance";

const surface = EditorView.theme({
  "&": {
    backgroundColor: "var(--background)",
    color: "var(--foreground)",
    fontSize: "var(--appearance-font-size-code, 13px)",
  },
  ".cm-scroller": {
    fontFamily: "var(--appearance-font-code, var(--font-mono, monospace))",
    lineHeight: "calc(var(--appearance-font-size-code, 13px) + 7px)",
  },
  ".cm-content": { caretColor: "var(--foreground)", paddingBlock: "8px" },
  ".cm-line": { paddingInlineStart: "2px" },
  ".cm-lineNumbers .cm-gutterElement": { minWidth: "27px" },
  ".cm-cursor": { borderLeftColor: "var(--foreground)" },
  ".cm-gutters": {
    backgroundColor: "var(--background)",
    color: "var(--text-secondary)",
    borderRightColor: "transparent",
  },
  ".cm-activeLine, .cm-activeLineGutter": { backgroundColor: "transparent" },
  "&.cm-focused .cm-activeLine, &.cm-focused .cm-activeLineGutter": { backgroundColor: "var(--surface-muted)" },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground": { backgroundColor: "var(--selection)" },
});

const glyph = (name: "chevron-up" | "chevron-down" | "close") => ({
  flex: "none",
  width: "28px",
  padding: "0",
  borderColor: "transparent",
  backgroundColor: "transparent",
  color: "var(--text-secondary)",
  // The words stay for a screen reader; the glyph takes their place.
  fontSize: "0",
  "&::before": {
    content: '""',
    display: "block",
    width: "16px",
    height: "16px",
    margin: "auto",
    backgroundColor: "currentColor",
    maskImage: `url("${icons[name]}")`,
    maskSize: "100% 100%",
  },
  "&:hover": { backgroundColor: "var(--surface-muted)", color: "var(--foreground)" },
});

const control = { boxSizing: "border-box", height: "28px", margin: "0", borderRadius: "var(--radius-control)" };
const closing = { ...control, ...glyph("close"), position: "absolute", top: "8px", right: "8px" };
const newLine = { content: '""', flexBasis: "100%" };

/** Find, replace and go to line with the fields and buttons of the app. */
const panels = [
  EditorState.phrases.of({
    next: "Next match",
    previous: "Previous match",
    all: "Select all",
    "match case": "Match case",
    regexp: "Regex",
    "by word": "Whole word",
    replace: "Replace",
    "replace all": "Replace all",
    go: "Go",
    close: "Close",
  }),
  EditorView.theme({
    ".cm-panels": { backgroundColor: "var(--surface)", color: "var(--foreground)", fontSize: "12px" },
    ".cm-panels.cm-panels-bottom": { borderTop: "1px solid var(--border)" },
    ".cm-panel.cm-search, .cm-panel.cm-dialog form": {
      display: "flex",
      flexWrap: "wrap",
      alignItems: "center",
      gap: "4px 8px",
    },
    ".cm-panel.cm-search, .cm-panel.cm-dialog": { padding: "8px 44px 8px 8px" },
    ".cm-panel label, .cm-panel.cm-search label": {
      display: "inline-flex",
      alignItems: "center",
      gap: "6px",
      margin: "0",
      whiteSpace: "nowrap",
      fontSize: "12px",
    },
    ".cm-panel input.cm-textfield": {
      ...control,
      flex: "0 1 320px",
      minWidth: "72px",
      padding: "0 8px",
      border: "1px solid transparent",
      backgroundColor: "var(--control-surface)",
      color: "var(--foreground)",
      fontSize: "14px",
      "&::placeholder": { color: "var(--color-muted)" },
      "&:hover": { borderColor: "var(--border-strong)" },
    },
    ".cm-panel button.cm-button": {
      ...control,
      padding: "0 10px",
      border: "1px solid var(--border)",
      backgroundColor: "var(--background)",
      backgroundImage: "none",
      fontSize: "14px",
      fontWeight: "500",
      "&:hover": { backgroundColor: "var(--surface-muted)" },
      "&:active": { backgroundColor: "var(--surface-pressed)", backgroundImage: "none" },
    },
    ".cm-panel.cm-search input[type=checkbox]": {
      width: "16px",
      height: "16px",
      margin: "0",
      accentColor: "var(--control-on)",
    },
    ".cm-panel.cm-search button.cm-button[name=prev]": glyph("chevron-up"),
    ".cm-panel.cm-search button.cm-button[name=next]": glyph("chevron-down"),
    ".cm-panel.cm-search button[name=close], .cm-panel button.cm-dialog-close": closing,
    // Three lines: find, how to find, replace.
    ".cm-panel.cm-search": {
      "& br": { display: "none" },
      "& [name=search]": { order: "1" },
      "& [name=prev]": { order: "2" },
      "& [name=next]": { order: "3" },
      "&::before": { ...newLine, order: "4" },
      "& label": { order: "5" },
      "& [name=select]": { order: "6" },
      "&::after": { ...newLine, order: "7" },
      "& [name=replace], & [name=replaceAll]": { order: "8" },
    },
  }),
];

function highlighting(dark: boolean) {
  const color = (key: string, light: string, night: string) =>
    `var(--appearance-syntax-${key}, ${dark ? night : light})`;
  return [
    EditorView.darkTheme.of(dark),
    syntaxHighlighting(
      HighlightStyle.define([
        { tag: tags.keyword, color: color("keyword", "#cf1740", "#ff6d8b") },
        { tag: tags.string, color: color("string", "#0a3069", "#a5d6ff") },
        { tag: tags.comment, color: "var(--appearance-syntax-comment, var(--text-secondary))", fontStyle: "italic" },
        { tag: tags.number, color: color("number", "#0550ae", "#79c0ff") },
        {
          tag: [tags.function(tags.variableName), tags.function(tags.propertyName)],
          color: color("function", "#6639ba", "#d2a8ff"),
        },
        { tag: [tags.typeName, tags.className], color: color("type", "#953800", "#ffa657") },
        { tag: tags.definition(tags.variableName), color: color("variable", "#a94406", "#ffa657") },
        { tag: [tags.variableName, tags.propertyName], color: "var(--appearance-syntax-variable, var(--foreground))" },
        {
          tag: [tags.bool, tags.null, tags.constant(tags.variableName)],
          color: color("constant", "#0550ae", "#79c0ff"),
        },
        { tag: tags.operator, color: color("operator", "#006e8c", "#56d4fc") },
      ]),
    ),
  ];
}

const styles = { dark: highlighting(true), light: highlighting(false) };

/** Reconfigure only the theme. Recreating the editor here would lose its history and in-flight draft. */
export function editorAppearance() {
  const scheme = new Compartment();
  let current = appearanceSnapshot();
  return {
    extension: [surface, panels, scheme.of(styles[current.mode])],
    watch(view: EditorView) {
      return subscribeAppearance(() => {
        const next = appearanceSnapshot();
        if (next.mode !== current.mode) view.dispatch({ effects: scheme.reconfigure(styles[next.mode]) });
        current = next;
        view.requestMeasure();
      });
    },
  };
}
