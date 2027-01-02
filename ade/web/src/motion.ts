import { motionTokens } from "@rokartur/ui/motion";
import type { Transition } from "motion/react";

/** The CSS tokens of motion.css and the kit's styles.css, for what JavaScript moves. */
export const ms = {
  instant: 75,
  exit: 110,
  fast: 130,
  standard: 170,
  spring: 280,
  layout: 220,
  considered: 260,
  travel: 320,
} as const;

// `animate` throws on a curve it cannot read: Safari knows linear() from 17.2.
const springs =
  typeof CSS !== "undefined" && CSS.supports("transition-timing-function", "linear(0, 1)")
    ? "linear(0, 0.0213, 0.0739, 0.1443, 0.2235, 0.305, 0.3849, 0.4606, 0.5305, 0.594, 0.6508, 0.7011, 0.7452, 0.7836, 0.8168, 0.8454, 0.8699, 0.8907, 0.9084, 0.9234, 0.9361, 0.9467, 0.9557, 0.9632, 0.9694, 0.9747, 0.979, 0.9826, 0.9857, 0.9882, 0.9902, 0.992, 0.9934, 0.9946, 0.9955, 0.9963, 1)"
    : "cubic-bezier(0.23, 1, 0.32, 1)";

export const ease = {
  enter: "cubic-bezier(0.23, 1, 0.32, 1)",
  exit: "cubic-bezier(0.4, 0, 0.2, 1)",
  standard: "cubic-bezier(0.2, 0, 0, 1)",
  press: "cubic-bezier(0.3, 0.6, 0.3, 1)",
  spring: springs,
  panel: "cubic-bezier(0, 0, 0.2, 1)",
  drawer: "cubic-bezier(0.32, 0.72, 0, 1)",
  pop: "cubic-bezier(0.3, 1.6, 0.6, 1)",
} as const;

/** For `transition` of `motion/react`. */
export const spring = motionTokens.spring;

/** Reduced motion, asked for by the system or by ADE's own setting. */
export const still = () => document.documentElement.dataset.reducedMotion === "true";

type Play = { duration: number; ease: string; delay?: number };

/** `element.animate`, or nothing under reduced motion: the element must already have the look the motion ends with. */
export function play(element: Element, keyframes: Keyframe[], { duration, ease, delay = 0 }: Play) {
  if (still()) return;
  return element.animate(keyframes, { duration, easing: ease, delay, fill: "backwards" });
}

/** A `ref` for a skeleton: what is put in its place fades in. */
export function fadesToContent(skeleton: Element | null) {
  if (!skeleton) return;
  return () => {
    const parent = skeleton.parentElement;
    if (!parent) return;
    const before = new Set(parent.children);
    // React runs this before it takes the skeleton away and puts the content in.
    queueMicrotask(() => {
      for (const child of parent.children)
        if (!before.has(child)) play(child, [{ opacity: 0 }, {}], { duration: ms.fast, ease: ease.enter });
    });
  };
}

/** `transition` of what comes and of what goes, for `motion/react`. */
export const arriving: Transition = { duration: ms.standard / 1000, ease: [...motionTokens.ease.enter] };
export const leaving: Transition = { duration: ms.exit / 1000, ease: [...motionTokens.ease.exit] };

/** `<AnimatePresence initial={false}>{shown && <motion.div {...rise} />}</AnimatePresence>` */
export const rise = {
  initial: { opacity: 0, y: 6 },
  animate: { opacity: 1, y: 0, transition: arriving },
  exit: { opacity: 0, y: 3, transition: leaving },
};

let offscreen: IntersectionObserver | undefined;

/** A `ref` for whatever moves without an end: it and what is in it rest while out of sight. */
export function pauseOffscreen(element: Element | null) {
  if (!element) return;
  offscreen ??= new IntersectionObserver((entries) => {
    for (const { target, isIntersecting } of entries) target.toggleAttribute("data-offscreen", !isIntersecting);
  });
  offscreen.observe(element);
  return () => offscreen?.unobserve(element);
}
