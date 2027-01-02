// The place and size of the floating preview in the chat, after T3 Code's `previewMiniPlayerLayout.ts`. Copyright (c)
// 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.

export type Size = { width: number; height: number };
export type Box = Size & { x: number; y: number };
export type Direction = "north" | "south" | "west" | "east" | "northwest" | "northeast" | "southwest" | "southeast";

export const EDGE_GAP = 12;
/** The buttons over the preview's upper edge need more. */
export const TOP_GAP = 24;
export const MIN_SIZE: Size = { width: 240, height: 150 };
const START_SIZE: Size = { width: 320, height: 320 };

const clamp = (value: number, low: number, high: number) => Math.min(Math.max(value, low), Math.max(low, high));

/** `box` moved, and made smaller when it has to be, until it is inside `host`. */
export function fitBox(box: Box, host: Size): Box {
  const width = Math.round(clamp(box.width, Math.min(MIN_SIZE.width, host.width), host.width - EDGE_GAP * 2));
  const height = Math.round(
    clamp(box.height, Math.min(MIN_SIZE.height, host.height), host.height - TOP_GAP - EDGE_GAP),
  );
  return {
    width,
    height,
    x: clamp(box.x, EDGE_GAP, host.width - EDGE_GAP - width),
    y: clamp(box.y, TOP_GAP, host.height - EDGE_GAP - height),
  };
}

/** Where a preview nobody moved goes: the upper right corner, under the thread's details when they are there. */
export function startBox(host: Size, details?: { right: number; bottom: number }): Box {
  const right = details?.right ?? host.width - EDGE_GAP;
  const y = details ? details.bottom + TOP_GAP : TOP_GAP;
  return fitBox({ ...START_SIZE, x: right - START_SIZE.width, y }, host);
}

/** `start` with the edges `direction` names moved by `by`; the others stay where they are. */
export function resizeBox(start: Box, direction: Direction, by: { x: number; y: number }, host: Size): Box {
  let left = start.x;
  let top = start.y;
  let right = start.x + start.width;
  let bottom = start.y + start.height;
  if (direction.includes("west")) left = clamp(left + by.x, EDGE_GAP, right - MIN_SIZE.width);
  if (direction.includes("east")) right = clamp(right + by.x, left + MIN_SIZE.width, host.width - EDGE_GAP);
  if (direction.includes("north")) top = clamp(top + by.y, TOP_GAP, bottom - MIN_SIZE.height);
  if (direction.includes("south")) bottom = clamp(bottom + by.y, top + MIN_SIZE.height, host.height - EDGE_GAP);
  return { x: left, y: top, width: right - left, height: bottom - top };
}

const KEY = "agent:floating-preview";

export function savedBox(): Box | null {
  try {
    const box: unknown = JSON.parse(localStorage.getItem(KEY) ?? "null");
    return isBox(box) ? box : null;
  } catch {
    return null;
  }
}

export function saveBox(box: Box) {
  try {
    localStorage.setItem(KEY, JSON.stringify(box));
  } catch {
    // Without storage the place lasts as long as the preview.
  }
}

function isBox(value: unknown): value is Box {
  if (typeof value !== "object" || value === null) return false;
  const fields = value as Record<string, unknown>;
  return ["x", "y", "width", "height"].every((name) => Number.isFinite(fields[name]));
}
