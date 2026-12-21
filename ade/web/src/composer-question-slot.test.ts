import { describe, expect, test } from "vitest";
import { NO_SLOT, placeSlot, settleFocus } from "./composer-question-slot";

const footer = { name: "footer" };
const first = { name: "first answer" };
const second = { name: "second answer" };

describe("the place a question gives the composer's controls (SES-01)", () => {
  test("without a written answer open there is none", () => {
    expect(NO_SLOT).toEqual({ host: null, field: null, placement: 0 });
    expect(placeSlot(NO_SLOT, null, null)).toBe(NO_SLOT);
  });

  test("an open answer names where the controls go and the field the words are for", () => {
    const slot = placeSlot(NO_SLOT, footer, first);
    expect(slot).toEqual({ host: footer, field: first, placement: 1 });
  });

  test("the same place named again changes nothing, so nothing is drawn again", () => {
    const slot = placeSlot(NO_SLOT, footer, first);
    expect(placeSlot(slot, footer, first)).toBe(slot);
  });

  test("a closed answer takes the place away and keeps the count", () => {
    const slot = placeSlot(placeSlot(NO_SLOT, footer, first), null, null);
    expect(slot).toEqual({ host: null, field: null, placement: 1 });
    expect(placeSlot(slot, null, null)).toBe(slot);
  });

  test("the next question is another placement, though its footer is the same one: voice input starts over", () => {
    const one = placeSlot(NO_SLOT, footer, first);
    // The form takes the place away and gives it back within one commit.
    const two = placeSlot(placeSlot(one, null, null), footer, second);
    expect(two).toEqual({ host: footer, field: second, placement: 2 });
    expect(two.placement).not.toBe(one.placement);
  });

  test("the same answer opened again is another placement too", () => {
    const one = placeSlot(NO_SLOT, footer, first);
    const again = placeSlot(placeSlot(one, null, null), footer, first);
    expect(again.placement).toBe(2);
  });

  test("another field without the place being taken away first counts as well", () => {
    const one = placeSlot(NO_SLOT, footer, first);
    expect(placeSlot(one, footer, second)).toEqual({ host: footer, field: second, placement: 2 });
  });

  test("an answer without a field still has its place: the controls show, voice input has nowhere to write", () => {
    expect(placeSlot(NO_SLOT, footer, null)).toEqual({ host: footer, field: null, placement: 1 });
  });
});

/** A page where the focus is on `active`, an answer field in it, and the frames asked for, run one by one. */
function page() {
  const body = { closest: () => null };
  const frames: (() => void)[] = [];
  const doc = { body, activeElement: body as { closest(selector: string): unknown } | null, focused: true };
  const field = {
    isConnected: true,
    took: 0,
    ownerDocument: {
      body,
      get activeElement() {
        return doc.activeElement;
      },
      hasFocus: () => doc.focused,
    },
    focus() {
      this.took += 1;
    },
  };
  const menu = { closest: (selector: string) => (selector === '[role="menu"]' ? menu : null) };
  const elsewhere = { closest: () => null };
  return { doc, field, frames, menu, elsewhere, schedule: (look: () => void) => frames.push(look) };
}

describe("the focus after a pick under a question (SES-01)", () => {
  test("focus that fell nowhere, as the kit sends it to the hidden message field, goes to the answer", () => {
    const { field, frames, schedule } = page();
    settleFocus(field, schedule);
    expect(field.took).toBe(0);
    frames.shift()!();
    expect(field.took).toBe(1);
    expect(frames).toHaveLength(0);
  });

  test("focus that went somewhere, as into the dialog a pick opened, is left there", () => {
    const { doc, field, frames, elsewhere, schedule } = page();
    doc.activeElement = elsewhere;
    settleFocus(field, schedule);
    frames.shift()!();
    expect(field.took).toBe(0);
    expect(frames).toHaveLength(0);
  });

  test("a menu that is still closing is waited for", () => {
    const { doc, field, frames, menu, schedule } = page();
    doc.activeElement = menu;
    settleFocus(field, schedule);
    frames.shift()!();
    frames.shift()!();
    expect(field.took).toBe(0);
    doc.activeElement = doc.body;
    frames.shift()!();
    expect(field.took).toBe(1);
    expect(frames).toHaveLength(0);
  });

  test("a menu that stays open is not waited for forever, and the focus is never taken out of it", () => {
    const { doc, field, frames, menu, schedule } = page();
    doc.activeElement = menu;
    settleFocus(field, schedule);
    let ran = 0;
    while (frames.length > 0 && ran < 1000) {
      frames.shift()!();
      ran += 1;
    }
    expect(ran).toBeLessThan(100);
    expect(field.took).toBe(0);
  });

  test("a window that lost the focus, or an answer that is gone, takes none", () => {
    const away = page();
    away.doc.focused = false;
    settleFocus(away.field, away.schedule);
    away.frames.shift()!();
    expect(away.field.took).toBe(0);

    const gone = page();
    gone.field.isConnected = false;
    settleFocus(gone.field, gone.schedule);
    gone.frames.shift()!();
    expect(gone.field.took).toBe(0);
  });
});
