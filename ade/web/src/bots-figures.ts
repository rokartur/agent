// The bots' figures: ADE's own drawings, one family made of Agent's mark. The mark is a head with three bars that fade
// behind it; a bot is that head stood upright, with a face, and the bars fade under it as its body. Every figure has
// the same body, so its head and face tell it apart at 14 px. A bot's `avatar` number picks the head and the color.

/** The part of the drawing a figure shows, tight around it, so a small one loses no room. */
export const VIEW = "1.5 1.75 21 21";
/** The bars of the body, under a head that ends at 15. Each fades as in the mark. */
export const BARS = [
  { y: 15, opacity: 0.75 },
  { y: 17.5, opacity: 0.5 },
  { y: 20, opacity: 0.25 },
] as const;

/** Faces look a little to the right, where the mark points and where a bot's name stands. */
const FACES = {
  tall: "M8.6 8.9a1.2 1.2 0 0 1 2.4 0v2.7a1.2 1.2 0 0 1-2.4 0zM13.8 8.9a1.2 1.2 0 0 1 2.4 0v2.7a1.2 1.2 0 0 1-2.4 0z",
  round: "M8 10.5a1.7 1.7 0 0 1 3.4 0a1.7 1.7 0 0 1-3.4 0zM13.6 10.5a1.7 1.7 0 0 1 3.4 0a1.7 1.7 0 0 1-3.4 0z",
  visor: "M8.7 9h7.6a1.5 1.5 0 0 1 0 3h-7.6a1.5 1.5 0 0 1 0-3z",
  one: "M10.3 10.3a2.5 2.5 0 0 1 5 0a2.5 2.5 0 0 1-5 0z",
  /** A shell's prompt. */
  prompt: "M7.7 7.4 9.1 6.1 13 9.9 9.1 13.7 7.7 12.4 10.2 9.9zM13.2 11.8h4v1.9h-4z",
} as const;
/** The eyes of a paused bot. */
export const ASLEEP = "M8 10.2h3.4v1.5h-3.4zM13.4 10.2h3.4v1.5h-3.4z";

const DRAWINGS = {
  agent: { head: "M4.5 9.5 12 3l7.5 6.5V15h-15z", face: "tall" },
  ghost: { head: "M4.5 11a7.5 7.5 0 0 1 15 0v4h-15z", face: "tall" },
  terminal: { head: "M4.5 4.5h15V15h-15z", face: "prompt" },
  cat: { head: "M4.5 3 9 6.5h6L19.5 3v12h-15z", face: "tall" },
  robot: { head: "M4.5 6.5h6.5v-3h2v3h6.5V15h-15z", face: "round" },
  bull: {
    head: "M2.5 3.5C3 6 4.5 6.5 6.5 6.5h11c2 0 3.5-.5 4-3 .8 3.2-.3 5-2 5.7V15h-15V9.2c-1.7-.7-2.8-2.5-2-5.7z",
    face: "round",
  },
  hat: { head: "M7.5 3h9v3.5h4.5v2h-1.5V15h-15V8.5H3v-2h4.5z", face: "tall" },
  bunny: { head: "M6 2.5h3v4.5h6V2.5h3v4.5l1.5 1.5V15h-15V8.5L6 7z", face: "tall" },
  crown: { head: "M4.5 4 8.25 7 12 3.5 15.75 7l3.75-3v11h-15z", face: "round" },
  visor: { head: "M8.5 4h7l4 4.5V15h-15V8.5z", face: "visor" },
  fin: { head: "M4.5 10C6 5.5 11 3 19.5 3v12h-15z", face: "one" },
  cloud: {
    head: "M4.5 9.5a3.7 3.7 0 0 1 4-3.8 4.2 4.2 0 0 1 7.4.3 3.7 3.7 0 0 1 3.6 3.7V15h-15z",
    face: "tall",
  },
} as const satisfies Record<string, { head: string; face: keyof typeof FACES }>;

export type Drawing = keyof typeof DRAWINGS;
export const DRAWING_NAMES = Object.keys(DRAWINGS) as Drawing[];
/** By name, in both themes: enough contrast for the white face, and with a white and a near-black panel. */
export const FIGURE_COLORS = {
  violet: "#7257e8",
  pink: "#db3f86",
  orange: "#d2602a",
  purple: "#9547cc",
  teal: "#0f8577",
  red: "#cc3b3b",
  magenta: "#b8409f",
  blue: "#2f6fe0",
  amber: "#a86f0b",
  green: "#33803f",
} as const;
export type FigureColor = keyof typeof FIGURE_COLORS;
export const COLOR_NAMES = Object.keys(FIGURE_COLORS) as FigureColor[];

/** The drawing and color of a bot's number. */
export function figureOf(avatar: number): { drawing: Drawing; color: FigureColor } {
  const number = Math.abs(Math.trunc(avatar)) || 0;
  return {
    drawing: DRAWING_NAMES[number % DRAWING_NAMES.length]!,
    color: COLOR_NAMES[Math.floor(number / DRAWING_NAMES.length) % COLOR_NAMES.length]!,
  };
}

/** The number of a chosen drawing and color; never 0, which lets Rust pick one. */
export function avatarOf(drawing: Drawing, color: FigureColor): number {
  const number = DRAWING_NAMES.indexOf(drawing) + DRAWING_NAMES.length * COLOR_NAMES.indexOf(color);
  return number || DRAWING_NAMES.length * COLOR_NAMES.length;
}

export const headOf = (drawing: Drawing) => DRAWINGS[drawing].head;
export const faceOf = (drawing: Drawing) => FACES[DRAWINGS[drawing].face];
