// The icons Agent can have: its own mark or a bot's figure, white on black, black on white or in a color on black, near
// or far, and in a mood. `app-icon-drawing.ts` knows where everything goes: `scripts/app-icons.ts` renders the bodies
// with Apple's Icon Composer into `public/app-icons`, and the app adds the eyes.
import { DRAWING_NAMES } from "./bots-figures";

/** The top and the bottom of a figure. Livelier than the bots' own colors, which are toned down to be read at 14 px. */
export const ICON_TONES = {
  white: ["#ffffff", "#e6e6eb"],
  black: ["#3b3b42", "#000000"],
  red: ["#ff8a80", "#ff1f35"],
  orange: ["#ffb950", "#ff6200"],
  yellow: ["#ffea66", "#ffb300"],
  green: ["#8df58f", "#0fc43a"],
  teal: ["#66f5e3", "#00b9ae"],
  blue: ["#73c8ff", "#0a66ff"],
  violet: ["#a98fff", "#6233ff"],
  purple: ["#dd94ff", "#a01cff"],
  magenta: ["#ff85f1", "#ea12c9"],
  pink: ["#ff94c8", "#ff2484"],
} as const;
export type IconTone = keyof typeof ICON_TONES;
export const TONE_NAMES = Object.keys(ICON_TONES) as IconTone[];
/** "agent" is Agent's mark, with eyes. */
export const SHAPE_NAMES = ["agent", ...DRAWING_NAMES] as const;
export type IconShape = (typeof SHAPE_NAMES)[number];
/** Close leans out of the corner past the tile's edges, and far stands whole in the middle. */
export const DISTANCES = ["close", "medium", "far"] as const;
export type IconDistance = (typeof DISTANCES)[number];

/** What the eyes say. */
export const MOODS = [
  "calm",
  "happy",
  "laughing",
  "winking",
  "loving",
  "starry",
  "surprised",
  "bored",
  "sleepy",
  "sad",
  "angry",
  "dizzy",
] as const;
export type IconMood = (typeof MOODS)[number];

export type IconParts = { shape: IconShape; tone: IconTone; distance: IconDistance; mood: IconMood };
export type IconBody = `${IconShape}-${IconTone}-${IconDistance}`;
export type AppIcon = `${IconBody}-${IconMood}`;
export const iconOf = ({ shape, tone, distance, mood }: IconParts): AppIcon => `${shape}-${tone}-${distance}-${mood}`;
export function partsOf(icon: AppIcon): IconParts {
  const [shape, tone, distance, mood] = icon.split("-") as [IconShape, IconTone, IconDistance, IconMood];
  return { shape, tone, distance, mood };
}

/** The rendered pictures, without eyes. */
export const ICON_BODIES: readonly IconBody[] = SHAPE_NAMES.flatMap((shape) =>
  TONE_NAMES.flatMap((tone) => DISTANCES.map((distance) => `${shape}-${tone}-${distance}` as const)),
);
export const bodyPicture = ({ shape, tone, distance }: IconParts) => `/app-icons/${shape}-${tone}-${distance}.webp`;
export const APP_ICONS: readonly AppIcon[] = ICON_BODIES.flatMap((body) =>
  MOODS.map((mood) => `${body}-${mood}` as const),
);
/** The icon Agent is built with. */
export const OWN_ICON: AppIcon = "agent-white-medium-calm";
