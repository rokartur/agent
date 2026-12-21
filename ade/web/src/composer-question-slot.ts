// While an agent's question is answered in writing, its form takes the composer's place and offers a place in its own
// footer for the composer's pickers and voice input, naming the field the words go to (SES-01; T3 Code draws the same
// footer under a pending question, `ChatComposer.tsx` at 6517).

export type QuestionSlot<Host, Field> = {
  /** Where the controls are drawn, or null while no written answer is open. */
  host: Host | null;
  /** The answer's field: the only one voice input may write to. Null when the answer has none. */
  field: Field | null;
  /** Counts the placements. Voice input starts over with each, so a recording never outlives the field it began in. */
  placement: number;
};

export const NO_SLOT: QuestionSlot<never, never> = { host: null, field: null, placement: 0 };

/**
 * The slot after the form named `host` and `field`, or took them away with nulls. A form that moves to its next
 * question takes the place away and gives it back within one commit: that is a new placement, as is any other field.
 * The same place named again returns the slot itself, so nothing is drawn again.
 */
export function placeSlot<Host, Field>(
  slot: QuestionSlot<Host, Field>,
  host: Host | null,
  field: Field | null,
): QuestionSlot<Host, Field> {
  if (host === null) return slot.host === null ? slot : { host: null, field: null, placement: slot.placement };
  if (slot.host === host && slot.field === field) return slot;
  return { host, field, placement: slot.placement + 1 };
}

/** What `settleFocus` asks of the answer's field and of its page. */
type Focusable = {
  isConnected: boolean;
  focus(options?: { preventScroll?: boolean }): void;
  ownerDocument: {
    body: unknown;
    activeElement: { closest(selector: string): unknown } | null;
    hasFocus(): boolean;
  };
};

/** How many frames a closing menu is given to hand the focus back. */
const SETTLE_FRAMES = 30;

/**
 * After a pick, or a menu closed with Escape, the kit sends the focus to the message field. A question hides that
 * field, so the focus lands nowhere: once it has, it goes to the answer. Focus that went somewhere, as into a dialog
 * the pick opened, stays there, and so does focus in a menu that is still open.
 */
export function settleFocus(
  field: Focusable,
  schedule: (look: () => void) => unknown = (look) => requestAnimationFrame(look),
) {
  const page = field.ownerDocument;
  let frames = SETTLE_FRAMES;
  const look = () => {
    const active = page.activeElement;
    if (!active || active === page.body) {
      if (field.isConnected && page.hasFocus()) field.focus({ preventScroll: true });
      return;
    }
    // Still in the menu that is closing: its focus has not been handed back yet.
    if (active.closest('[role="menu"]') && frames-- > 0) schedule(look);
  };
  schedule(look);
}
