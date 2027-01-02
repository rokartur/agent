import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { Compartment, EditorState } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { tags } from "@lezer/highlight";
import { icons } from "virtual:icons";
import { appearanceSnapshot, subscribeAppearance } from "./appearance";

/** T3 Code's file surface, a step above the page in dark. */
const ground = "color-mix(in srgb, var(--surface-raised) 90%, var(--background))";

const surface = EditorView.theme({
  "&": {
    backgroundColor: ground,
    color: "var(--foreground)",
    fontSize: "var(--appearance-font-size-code, 13px)",
  },
  ".cm-scroller": {
    fontFamily: "var(--appearance-font-code, var(--font-mono, monospace))",
    lineHeight: "calc(var(--appearance-font-size-code, 13px) + 7px)",
  },
  ".cm-content": { caretColor: "var(--foreground)", paddingBlock: "8px" },
  ".cm-line": { paddingInlineStart: "4px" },
  ".cm-lineNumbers .cm-gutterElement": { minWidth: "35px" },
  ".cm-cursor": { borderLeftColor: "var(--foreground)" },
  ".cm-gutters": {
    backgroundColor: ground,
    color: "var(--text-muted)",
    borderRightColor: "transparent",
  },
  ".cm-activeLine, .cm-activeLineGutter": { backgroundColor: "transparent" },
  "&.cm-focused .cm-activeLine, &.cm-focused .cm-activeLineGutter, [data-at-line] & .cm-activeLine, [data-at-line] & .cm-activeLineGutter":
    {
      backgroundColor: "color-mix(in srgb, var(--system-accent) 12%, transparent)",
    },
  "&.cm-focused .cm-selectionBackground, .cm-selectionBackground": { backgroundColor: "var(--selection)" },
});

const control = { boxSizing: "border-box", height: "28px", margin: "0", borderRadius: "var(--radius-control)" };

/** Go to line with the fields and buttons of the app, and the matches of a search in the colors of every find bar. */
const panels = [
  EditorState.phrases.of({ go: "Go", close: "Close" }),
  EditorView.theme({
    ".cm-searchMatch": { backgroundColor: "var(--find-match)", color: "var(--find-match-text)" },
    ".cm-searchMatch *": { color: "inherit" },
    ".cm-searchMatch.cm-searchMatch-selected": {
      backgroundColor: "var(--find-current)",
      color: "var(--find-current-text)",
    },
    ".cm-panels": { backgroundColor: "var(--surface)", color: "var(--foreground)", fontSize: "12px" },
    ".cm-panels.cm-panels-top": { border: "none", backgroundColor: "transparent" },
    ".cm-panels.cm-panels-bottom": { borderTop: "1px solid var(--border)" },
    ".cm-panel.cm-dialog form": {
      display: "flex",
      flexWrap: "wrap",
      alignItems: "center",
      gap: "4px 8px",
    },
    ".cm-panel.cm-dialog": { padding: "8px 44px 8px 8px" },
    ".cm-panel label": {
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
    ".cm-panel button.cm-dialog-close": {
      ...control,
      position: "absolute",
      top: "8px",
      right: "8px",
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
        maskImage: `url("${icons.close}")`,
        maskSize: "100% 100%",
      },
      "&:hover": { backgroundColor: "var(--surface-muted)", color: "var(--foreground)" },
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
