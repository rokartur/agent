// The toolbar of the drawing dialog rendered to a string. The drawing itself is geometry and paint calls, tested in
// annotate.test.ts; a canvas and a pointer exist only in the app, where annotate.e2e.ts drives them.
import type { ComponentProps } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, test } from "vitest";
import { ANNOTATION_COLORS } from "./annotate";
import { AnnotateToolbar } from "./annotate-dialog.tsx";

const noop = () => {};
const props: ComponentProps<typeof AnnotateToolbar> = {
  tool: "arrow",
  color: ANNOTATION_COLORS[1],
  canUndo: true,
  ready: true,
  saving: false,
  onTool: noop,
  onColor: noop,
  onUndo: noop,
  onCancel: noop,
  onDone: noop,
};

/** The buttons of a rendered string: their attributes and their visible text, as the ui kit nests spans inside. */
function buttons(markup: string) {
  return [...markup.matchAll(/<button\b([^>]*)>([\s\S]*?)<\/button>/g)].map((found) => ({
    label: /aria-label="([^"]*)"/.exec(found[1] ?? "")?.[1] ?? (found[2] ?? "").replace(/<[^>]+>/g, ""),
    pressed: /\saria-pressed="true"/.test(found[1] ?? ""),
    disabled: /\sdisabled=""/.test(found[1] ?? ""),
    attrs: found[1] ?? "",
  }));
}

describe("the drawing toolbar (AN-01, AN-02, AN-05)", () => {
  test("offers five tools, six colours, undo and the two ways out, in that order", () => {
    const html = renderToStaticMarkup(<AnnotateToolbar {...props} />);
    expect(html).toContain('role="group" aria-label="Drawing tool"');
    expect(html).toContain('role="group" aria-label="Stroke color"');
    expect(buttons(html).map((button) => button.label)).toEqual([
      "Draw",
      "Arrow",
      "Rectangle",
      "Text",
      "Erase",
      "Accent",
      "Red",
      "Amber",
      "Green",
      "White",
      "Black",
      "Undo",
      "Cancel",
      "Done",
    ]);
    expect(buttons(html).every((button) => !button.disabled)).toBe(true);
  });

  test("the chosen tool and colour are the pressed ones", () => {
    const html = renderToStaticMarkup(<AnnotateToolbar {...props} />);
    const pressed = (markup: string) =>
      buttons(markup)
        .filter((button) => button.pressed)
        .map((button) => button.label);
    expect(pressed(html)).toEqual(["Arrow", "Red"]);
    const other = renderToStaticMarkup(<AnnotateToolbar {...props} tool="erase" color={ANNOTATION_COLORS[0]} />);
    expect(pressed(other)).toEqual(["Erase", "Accent"]);
  });

  test("each tool names its key, and each colour shows itself", () => {
    const html = renderToStaticMarkup(<AnnotateToolbar {...props} />);
    for (const title of ["Draw (D)", "Arrow (A)", "Rectangle (R)", "Text (T)", "Erase (E)", "Undo (⌘Z)"]) {
      expect(html).toContain(`title="${title}"`);
    }
    const swatches = buttons(html).slice(5, 11);
    expect(swatches.map((button) => /style="background:([^"]*)"/.exec(button.attrs)?.[1])).toEqual(ANNOTATION_COLORS);
  });

  test("until the picture is decoded nothing can be drawn or finished, only cancelled", () => {
    const html = renderToStaticMarkup(<AnnotateToolbar {...props} ready={false} canUndo={false} />);
    expect(
      buttons(html)
        .filter((button) => !button.disabled)
        .map((button) => button.label),
    ).toEqual(["Cancel"]);
  });

  test("with nothing drawn there is nothing to undo", () => {
    const html = renderToStaticMarkup(<AnnotateToolbar {...props} canUndo={false} />);
    expect(buttons(html).find((button) => button.label === "Undo")?.disabled).toBe(true);
  });

  test("while the copy is saved Cancel waits and Done is busy", () => {
    const html = renderToStaticMarkup(<AnnotateToolbar {...props} saving />);
    const found = buttons(html);
    expect(found.find((button) => button.label === "Cancel")?.disabled).toBe(true);
    expect(found.at(-1)?.attrs).toContain('aria-busy="true"');
  });
});
