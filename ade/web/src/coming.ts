import { useLayoutEffect, useRef, type RefObject } from "react";
import { ghostOf } from "./list-motion";
import { ease, ms, play, still } from "./motion";

/** How far from its place a part is seen, and how large. */
type Pose = { x?: number; y?: number; scale?: number };

type Options = {
  from: Pose;
  /** Asked as the part goes. */
  to: Pose | (() => Pose);
  /** Asked at both: false puts it there, or takes it away, at once. */
  when?: () => boolean;
  /** Those beside it glide into the room it leaves, in the part this names; none when it names none. */
  close?: (node: HTMLElement) => Element | null;
  /** For what answers a drag: no slower than a hover. */
  quick?: boolean;
};

const frame = ({ x = 0, y = 0, scale = 1 }: Pose, opacity: number) => ({ opacity, translate: `${x}px ${y}px`, scale });

/**
 * A part of the conversation that comes and goes is seen doing so, wherever React puts it. The room it takes or leaves
 * is there at once: nothing here moves the message field. What a thread opens with stands still (`useSettled`).
 */
export function useComing(ref: RefObject<HTMLElement | null>, options: Options) {
  const latest = useRef(options);
  latest.current = options;
  useLayoutEffect(() => {
    const node = ref.current!;
    const moves = () => isWatched(node) && latest.current.when?.() !== false;
    const { from, quick } = latest.current;
    const coming = moves()
      ? play(node, [frame(from, 0), frame({}, 1)], {
          duration: quick ? ms.fast : ms.standard,
          ease: from.scale && !quick ? ease.spring : ease.enter,
        })
      : undefined;
    return () => {
      coming?.cancel();
      if (!moves()) return;
      const { to, close } = latest.current;
      const go = leaves(node, typeof to === "function" ? to() : to, quick ? ms.instant : ms.exit);
      const ground = close?.(node);
      const others = ground && glides(node, ground);
      // After this commit and before the next picture. A part React only connects anew, as strict mode does, stays.
      queueMicrotask(() => {
        if (node.isConnected) return;
        go();
        others?.();
      });
    };
  }, [ref]);
}

/** From the second picture of a conversation on, what comes into it is seen coming. */
export function useSettled(composer: RefObject<HTMLElement | null>) {
  useLayoutEffect(() => {
    const chat = chatOf(composer.current!);
    if (!chat) return;
    const next = requestAnimationFrame(() => (chat.dataset.settled = ""));
    // React asks the composer before its parts, so a thread that closes leaves no copies.
    return () => {
      cancelAnimationFrame(next);
      delete chat.dataset.settled;
    };
  }, [composer]);
}

const chatOf = (node: HTMLElement) => node.closest<HTMLElement>(".chat-body");

export const isWatched = (node: HTMLElement) =>
  !still() && chatOf(node)?.dataset.settled !== undefined && node.getClientRects().length > 0;

/** Reads where `node` stands. Called once it is gone, the answer fades a picture of it there. */
export function leaves(node: HTMLElement, to: Pose, duration: number = ms.exit) {
  const box = node.getBoundingClientRect();
  const parent = node.parentElement!;
  const host = node.closest<HTMLElement>(".composer-wrap") ?? chatOf(node)!;
  const inForm = node.closest("form") !== null;
  const follows = node.previousElementSibling !== null;
  return () => {
    const ghost = ghostOf({ element: node, left: 0, width: box.width }, { start: 0, size: box.height });
    if (follows) ghost.dataset.follows = "";
    ghost.style.maxWidth = "none";
    // The address of a file's picture ends with the file: a copy could not load it again.
    const drawn = node.querySelectorAll("img");
    ghost.querySelectorAll("img").forEach((copy, at) => copy.replaceWith(drawn[at]));
    // The rules of a part may need its parent.
    const frameOf = parent === host ? document.createElement("div") : (parent.cloneNode(false) as HTMLElement);
    frameOf.removeAttribute("id");
    frameOf.ariaHidden = "true";
    frameOf.dataset.ghost = "";
    frameOf.style.cssText = `position:absolute;display:block;box-sizing:border-box;inset:0 auto auto 0;width:${box.width}px;height:${box.height}px;margin:0;padding:0;border:0;background:none;box-shadow:none;overflow:visible;pointer-events:none;z-index:${inForm ? 2 : 0}`;
    frameOf.append(ghost);
    host.append(frameOf);
    const at = frameOf.getBoundingClientRect();
    frameOf.style.top = `${box.top - at.top}px`;
    frameOf.style.left = `${box.left - at.left}px`;
    const going = play(ghost, [frame({}, 1), frame(to, 0)], { duration, ease: ease.exit });
    if (going) going.onfinish = () => frameOf.remove();
    else frameOf.remove();
  };
}

/** Reads where the parts beside `node` stand. Called once it is gone, the answer glides them to their new places. */
function glides(node: HTMLElement, ground: Element) {
  const places = placesOf(
    ground,
    [...node.parentElement!.children].filter((other) => other !== node),
  );
  return () => glide(ground, places);
}

export type Places = Map<Element, { x: number; y: number }>;

/** Where each of `parts` stands in `ground`, moving ones where they are seen. */
export function placesOf(ground: Element, parts: Iterable<Element>): Places {
  const origin = ground.getBoundingClientRect();
  return new Map(
    [...parts].map((part) => {
      const box = part.getBoundingClientRect();
      return [part, { x: box.left - origin.left, y: box.top - origin.top }];
    }),
  );
}

const gliding = new WeakMap<Element, Animation>();

/** Moves those of `places` that are still in `ground` from there to where they stand now. */
export function glide(ground: Element, places: Places) {
  if (still()) return;
  const parts = [...places.keys()].filter((part) => ground.contains(part));
  for (const part of parts) gliding.get(part)?.cancel();
  for (const [part, now] of placesOf(ground, parts)) {
    const was = places.get(part)!;
    const [x, y] = [was.x - now.x, was.y - now.y];
    if (Math.abs(x) < 0.5 && Math.abs(y) < 0.5) continue;
    const move = [{ translate: `${x}px ${y}px` }, { translate: "0px 0px" }];
    gliding.set(part, play(part, move, { duration: ms.spring, ease: ease.spring })!);
  }
}
