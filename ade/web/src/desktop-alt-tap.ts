// A lone Alt tap opens the application menu off macOS, after T3 Code's `apps/desktop/src/window/AltMenuTap.ts` at
// 3f4e5a2. The window has no menu bar there (its title bar is the page's), so Alt has nothing to reveal: the tap pops
// the menu up instead. Any other key held with Alt, before or during, is a chord and opens nothing.
// T3 Code watches the keys in Electron's main process; a system web view has no such hook, so the page watches its own.

export type AltKeyInput = {
  type: "keyDown" | "keyUp";
  key: string;
  code: string;
  control: boolean;
  shift: boolean;
  meta: boolean;
  isAutoRepeat: boolean;
};

export function makeAltMenuTap(open: () => void) {
  const held = new Set<string>();
  let armedCode: string | null = null;
  return {
    onKey(input: AltKeyInput) {
      if (input.type === "keyDown") {
        if (input.isAutoRepeat) {
          // On refocus this can be the first evidence that a key is still down.
          held.add(input.code);
          if (input.code !== armedCode) armedCode = null;
          return;
        }
        const loneAlt = input.key === "Alt" && held.size === 0 && !input.control && !input.shift && !input.meta;
        armedCode = loneAlt ? input.code : null;
        held.add(input.code);
        return;
      }
      held.delete(input.code);
      if (input.code === armedCode) {
        armedCode = null;
        open();
      }
    },
    /** A click or a wheel turn with Alt down is a gesture of its own. */
    disarm() {
      armedCode = null;
    },
    /** Key releases that happen while unfocused never arrive. */
    reset() {
      armedCode = null;
      held.clear();
    },
  };
}

/** T3 Code's title bar heights: the menu opens under the title bar, at the window's left edge. */
export const MENU_ORIGIN_Y = { windows: 40, linux: 52 } as const;

/**
 * Watches `target`'s keys for the tap and calls `open`. Capture, so a terminal or an editor that stops the keys it
 * takes still lets the tap be seen. Returns the function that stops watching.
 */
export function watchAltMenuTap(target: EventTarget, open: () => void): () => void {
  const tap = makeAltMenuTap(open);
  const key = (type: AltKeyInput["type"]) => (raw: Event) => {
    const event = raw as KeyboardEvent;
    tap.onKey({
      type,
      key: event.key,
      code: event.code,
      control: event.ctrlKey,
      shift: event.shiftKey,
      meta: event.metaKey,
      isAutoRepeat: event.repeat,
    });
  };
  const down = key("keyDown");
  const up = key("keyUp");
  const options = { capture: true } as const;
  target.addEventListener("keydown", down, options);
  target.addEventListener("keyup", up, options);
  target.addEventListener("mousedown", tap.disarm, options);
  target.addEventListener("wheel", tap.disarm, { capture: true, passive: true });
  target.addEventListener("blur", tap.reset);
  return () => {
    target.removeEventListener("keydown", down, options);
    target.removeEventListener("keyup", up, options);
    target.removeEventListener("mousedown", tap.disarm, options);
    target.removeEventListener("wheel", tap.disarm, options);
    target.removeEventListener("blur", tap.reset);
  };
}
