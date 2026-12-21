import { describe, expect, test } from "vitest";
import { escapeStep, isDrawn, searchKeyAction, searchShortcut, sectionFocusTarget } from "./settings-nav-model";

const key = (over: Partial<Parameters<typeof searchShortcut>[0]> = {}) => ({
  key: "/",
  metaKey: false,
  ctrlKey: false,
  altKey: false,
  shiftKey: false,
  defaultPrevented: false,
  isComposing: false,
  ...over,
});
const page = { editable: false, insidePopup: false };

describe("moving through the sections with the keyboard", () => {
  test("the arrows move focus one section at a time and stop at the ends; Home and End jump", () => {
    expect(sectionFocusTarget("ArrowDown", 0, 24)).toBe(1);
    expect(sectionFocusTarget("ArrowDown", 23, 24)).toBe(23);
    expect(sectionFocusTarget("ArrowUp", 0, 24)).toBe(0);
    expect(sectionFocusTarget("ArrowUp", 5, 24)).toBe(4);
    expect(sectionFocusTarget("Home", 17, 24)).toBe(0);
    expect(sectionFocusTarget("End", 3, 24)).toBe(23);
  });

  test("any other key is the section's own, and an empty list has nowhere to go", () => {
    expect(sectionFocusTarget("Enter", 3, 24)).toBeUndefined();
    expect(sectionFocusTarget("a", 3, 24)).toBeUndefined();
    expect(sectionFocusTarget("ArrowDown", 0, 0)).toBeUndefined();
  });
});

describe("the search shortcuts", () => {
  test("/ and mod+f open the search from the page", () => {
    expect(searchShortcut(key(), page)).toBe("slash");
    expect(searchShortcut(key({ key: "f", metaKey: true }), page)).toBe("find");
    expect(searchShortcut(key({ key: "f", ctrlKey: true }), page)).toBe("find");
    expect(searchShortcut(key({ key: "F", metaKey: true }), page)).toBe("find");
  });

  test("/ typed into a field stays in the field, while mod+f still opens the search", () => {
    const field = { editable: true, insidePopup: false };
    expect(searchShortcut(key(), field)).toBeNull();
    expect(searchShortcut(key({ key: "f", metaKey: true }), field)).toBe("find");
  });

  test("neither fires inside a dialog or a menu, during composition, or once another handler took the key", () => {
    const popup = { editable: false, insidePopup: true };
    expect(searchShortcut(key(), popup)).toBeNull();
    expect(searchShortcut(key({ key: "f", metaKey: true }), popup)).toBeNull();
    expect(searchShortcut(key({ isComposing: true }), page)).toBeNull();
    expect(searchShortcut(key({ defaultPrevented: true }), page)).toBeNull();
  });

  test("modified variants are other shortcuts", () => {
    expect(searchShortcut(key({ key: "f", metaKey: true, shiftKey: true }), page)).toBeNull();
    expect(searchShortcut(key({ key: "f", metaKey: true, altKey: true }), page)).toBeNull();
    expect(searchShortcut(key({ key: "f" }), page)).toBeNull();
    expect(searchShortcut(key({ metaKey: true }), page)).toBeNull();
    expect(searchShortcut(key({ altKey: true }), page)).toBeNull();
    // A layout that types "/" with Shift (German Shift+7) still opens it; Shift on the Slash key types "?".
    expect(searchShortcut(key({ shiftKey: true }), page)).toBe("slash");
    expect(searchShortcut(key({ key: "?", shiftKey: true }), page)).toBeNull();
  });
});

describe("keys in the search field", () => {
  const typing = { query: "lang", repeat: false, composing: false, count: 3, active: 0 };

  test("the arrows walk the results and wrap", () => {
    expect(searchKeyAction({ ...typing, key: "ArrowDown" })).toEqual({ type: "move", index: 1 });
    expect(searchKeyAction({ ...typing, key: "ArrowDown", active: 2 })).toEqual({ type: "move", index: 0 });
    expect(searchKeyAction({ ...typing, key: "ArrowUp" })).toEqual({ type: "move", index: 2 });
  });

  test("Enter opens the highlighted result", () => {
    expect(searchKeyAction({ ...typing, key: "Enter", active: 1 })).toEqual({ type: "open", index: 1 });
  });

  test("Escape clears a query, and a held Escape does not fall through to close the page", () => {
    expect(searchKeyAction({ ...typing, key: "Escape" })).toEqual({ type: "clear" });
    expect(searchKeyAction({ ...typing, key: "Escape", query: "", repeat: true })).toEqual({ type: "clear" });
    expect(searchKeyAction({ ...typing, key: "Escape", query: "" })).toBeNull();
  });

  test("with no results the arrows and Enter do nothing, and composition keeps its keys", () => {
    expect(searchKeyAction({ ...typing, key: "ArrowDown", count: 0 })).toBeNull();
    expect(searchKeyAction({ ...typing, key: "Enter", count: 0 })).toBeNull();
    expect(searchKeyAction({ ...typing, key: "Escape", composing: true })).toBeNull();
    expect(searchKeyAction({ ...typing, key: "a" })).toBeNull();
  });
});

describe("Escape, one step at a time", () => {
  const idle = {
    searching: false,
    compactOpen: false,
    narrow: false,
    fromNavigation: false,
    composing: false,
    popupOpen: false,
    ownedBySection: false,
  };

  test("first it clears the query, then it closes Settings", () => {
    expect(escapeStep({ ...idle, searching: true, fromNavigation: true })).toBe("clear-search");
    expect(escapeStep({ ...idle, fromNavigation: true })).toBe("close");
  });

  test("in a narrow window the expanded search collapses to the icon rail before Settings closes", () => {
    const narrow = { ...idle, narrow: true, compactOpen: true, fromNavigation: true };
    expect(escapeStep({ ...narrow, searching: true })).toBe("clear-search");
    expect(escapeStep(narrow)).toBe("collapse-search");
    expect(escapeStep({ ...narrow, compactOpen: false })).toBe("close");
  });

  test("an open menu or dialog takes its own Escape, and so does a section that handles it itself", () => {
    expect(escapeStep({ ...idle, popupOpen: true })).toBeNull();
    expect(escapeStep({ ...idle, ownedBySection: true })).toBeNull();
    expect(escapeStep({ ...idle, composing: true })).toBeNull();
    // From the page's own rows Escape closes Settings.
    expect(escapeStep(idle)).toBe("close");
  });

  test("a query typed in the navigation is not cleared by Escape pressed in the page", () => {
    expect(escapeStep({ ...idle, searching: true })).toBe("close");
  });
});

describe("a popup that holds Escape is one on screen", () => {
  const boxes = (length: number) => () => ({ length });

  test("a list its control left in the page, hidden once it was closed, holds nothing", () => {
    expect(isDrawn({ checkVisibility: () => false, getClientRects: boxes(0) })).toBe(false);
    expect(isDrawn({ checkVisibility: () => true, getClientRects: boxes(1) })).toBe(true);
  });

  test("the browser is asked about the visibility property too, under both names it has had for that", () => {
    const asked: unknown[] = [];
    const popup = {
      checkVisibility(options?: object) {
        asked.push(options);
        return false;
      },
      getClientRects: boxes(1),
    };
    // What the browser answers stands, whatever the boxes say: a popup under visibility: hidden still has its box.
    expect(isDrawn(popup)).toBe(false);
    expect(asked).toEqual([{ checkVisibilityCSS: true, visibilityProperty: true }]);
  });

  test("a browser without that question is asked for the popup's boxes: none means it is not drawn", () => {
    expect(isDrawn({ getClientRects: boxes(0) })).toBe(false);
    expect(isDrawn({ getClientRects: boxes(2) })).toBe(true);
  });
});
