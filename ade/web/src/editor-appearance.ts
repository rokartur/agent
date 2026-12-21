import { HighlightStyle, syntaxHighlighting } from "@codemirror/language";
import { Compartment } from "@codemirror/state";
import { EditorView } from "@codemirror/view";
import { tags } from "@lezer/highlight";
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
    extension: [surface, scheme.of(styles[current.mode])],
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
