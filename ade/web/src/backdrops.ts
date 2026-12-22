// The pictures there are for the background of an empty session, in the order the settings show them. What each looks like
// is in backdrop-scenes.ts, which only the worker that draws them loads.
export const BACKDROPS = {
  horizon: "Horizon",
  eclipse: "Eclipse",
  aurora: "Aurora",
  galaxy: "Galaxy",
  nebula: "Nebula",
  hole: "Black hole",
  rings: "Rings",
  storm: "Storm",
  moon: "Moon",
  comet: "Comet",
  sea: "Moonrise",
  peaks: "Peaks",
  dunes: "Dunes",
  forest: "Forest",
  silk: "Silk",
} as const;

export type SceneId = keyof typeof BACKDROPS;
export const SCENE_IDS = Object.keys(BACKDROPS) as SceneId[];

/** A picture asked of the worker, in cells. */
export type SceneRequest = { scene: SceneId; columns: number; rows: number };
/** The request it answers, and how opaque each cell is, row by row. */
export type SceneReply = SceneRequest & { cells: Uint8Array<ArrayBuffer> };
