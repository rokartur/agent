import { ease, play, still } from "./motion";

const PIXELS = 24;
const PIXEL = 4;

/** A handful of dither pixels flies off the middle of `from`, once. For what happens once: setup is done, a star given. */
export function burst(from: Element | null) {
  if (!from || still()) return;
  const { left, top, width, height } = from.getBoundingClientRect();
  const field = document.createElement("div");
  field.ariaHidden = "true";
  Object.assign(field.style, {
    position: "fixed",
    left: `${left + width / 2}px`,
    top: `${top + height / 2}px`,
    zIndex: "1000",
    pointerEvents: "none",
  });
  document.body.append(field);
  const onGrid = (at: number) => Math.round(at / PIXEL) * PIXEL;
  for (let index = 0; index < PIXELS; index++) {
    const pixel = document.createElement("span");
    Object.assign(pixel.style, {
      position: "absolute",
      width: `${PIXEL}px`,
      height: `${PIXEL}px`,
      background: "var(--accent)",
    });
    field.append(pixel);
    const angle = (index / PIXELS) * 2 * Math.PI;
    const reach = 32 + ((index * 5) % 4) * 14;
    const to = `${onGrid(Math.cos(angle) * reach)}px ${onGrid(Math.sin(angle) * reach)}px`;
    const flight = play(pixel, [{ opacity: 1 }, { opacity: 1, offset: 0.4 }, { opacity: 0, translate: to }], {
      duration: 700,
      ease: ease.enter,
    });
    if (index === PIXELS - 1) flight!.onfinish = () => field.remove();
  }
}
