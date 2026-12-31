import { label, parse, type Stroke } from "./keys";

/** What a control does with the shortcut that does it, for its `title`: "Reload (⌘R)". */
export function titled(text: string, stroke: Stroke | null | undefined) {
  return stroke ? `${text} (${label(stroke)})` : text;
}

/** The same with a key the view itself hears, as `keybindings.json` writes it: "mod+r". */
export const titledKey = (text: string, key: string) => titled(text, parse(key));
