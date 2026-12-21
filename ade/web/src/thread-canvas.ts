import type { ChatWidth } from "./appearance-model";

// The space left for chat is measured inside the active dock, including during a split resize.
// The card can use excess margin while the composer stays centered. Once it reaches the
// clearance, the lane moves left before shrinking to its minimum reading width.
export function threadCanvas(
  bounds: Pick<DOMRect, "width" | "height"> | undefined,
  size: ChatWidth,
  rem: number,
  preference: "auto" | "shown" | "hidden",
) {
  const width = bounds?.width ?? 0;
  const card = 17.5 * rem;
  const padding = 3 * rem;
  const right = width - card - 12 - 32;
  const canFit = (bounds?.height ?? 0) >= 184 && right - padding >= 40 * rem;
  const inline = canFit && preference !== "hidden";
  const open = !!bounds && (inline || preference === "shown");
  if (!inline) return { open, inline, inset: 0 };
  const max = size === "comfortable" ? 46 * rem : size === "wide" ? 60 * rem : Infinity;
  const content = Math.min(max, width - padding * 2, right - padding);
  const x = Math.min((width - content) / 2, right - content);
  return { open, inline, inset: Math.max(0, width - 2 * x - content) };
}
