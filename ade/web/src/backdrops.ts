import { msg } from "./internationalization";

// The pictures there are for the background of an empty session, in the order the settings show them. What each looks like
// is in backdrop-scenes.ts, which only the worker that draws them loads.
export const BACKDROPS = {
  horizon: msg("Horizon"),
  eclipse: msg("Eclipse"),
  aurora: msg("Aurora"),
  galaxy: msg("Galaxy"),
  nebula: msg("Nebula"),
  hole: msg("Black hole"),
  rings: msg("Rings"),
  storm: msg("Storm"),
  moon: msg("Moon"),
  comet: msg("Comet"),
  sea: msg("Moonrise"),
  peaks: msg("Peaks"),
  dunes: msg("Dunes"),
  forest: msg("Forest"),
  silk: msg("Silk"),
} as const;

export type SceneId = keyof typeof BACKDROPS;
export const SCENE_IDS = Object.keys(BACKDROPS) as SceneId[];

/** A picture asked of the worker, in cells. */
export type SceneRequest = { scene: SceneId; columns: number; rows: number };
/** The request it answers, and how opaque each cell is, row by row. */
export type SceneReply = SceneRequest & { cells: Uint8Array<ArrayBuffer> };
