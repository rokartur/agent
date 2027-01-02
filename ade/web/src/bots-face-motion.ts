// The faces of the bots' panel stand side by side in lines. The lines are rows of its list and glide with them
// (`list-motion.ts`); here a face slides along its line, comes into it and leaves it.
import { useLayoutEffect, useRef, type RefObject } from "react";
import type { PanelItem } from "./bots-model";
import { ease, ms, play, still } from "./motion";

/** The line a bot's face stands in, and how many stand before it. */
export type FacePlace = { line: string; column: number };
export type FaceMove = { id: string } & (
  | { kind: "slide"; columns: number }
  | { kind: "come" }
  | ({ kind: "go" } & FacePlace)
);

export function placesOf(items: readonly PanelItem[]) {
  const places = new Map<string, FacePlace>();
  for (const item of items)
    if (item.kind === "faces")
      for (const [column, bot] of item.bots.entries()) places.set(bot.id, { line: item.key, column });
  return places;
}

/** What moves within the lines that stay. A line that comes or goes takes its faces with it. */
export function planFaces(before: ReadonlyMap<string, FacePlace>, after: ReadonlyMap<string, FacePlace>): FaceMove[] {
  const had = new Set([...before.values()].map(({ line }) => line));
  const has = new Set([...after.values()].map(({ line }) => line));
  const moves: FaceMove[] = [];
  for (const [id, { line, column }] of after) {
    const old = before.get(id);
    if (old?.line === line) {
      if (old.column !== column) moves.push({ id, kind: "slide", columns: old.column - column });
    } else if (had.has(line)) moves.push({ id, kind: "come" });
  }
  for (const [id, old] of before)
    if (after.get(id)?.line !== old.line && has.has(old.line)) moves.push({ id, kind: "go", ...old });
  return moves;
}

type Sliding = { animation: Animation; from: number };

/** Another `scope`, as another width or a filter, puts the faces in their places at once. */
export function useFaceMotion(inner: RefObject<HTMLElement | null>, items: readonly PanelItem[], scope: string) {
  const seen = useRef<{ scope: string; items: readonly PanelItem[]; faces: Map<string, HTMLElement> } | null>(null);
  const sliding = useRef(new Map<string, Sliding>());
  useLayoutEffect(() => {
    const panel = inner.current!;
    const was = seen.current;
    if (was?.items === items && was.scope === scope) {
      // Scrolled: the virtual list draws other lines.
      was.faces = facesIn(panel);
      return;
    }
    const faces = facesIn(panel);
    seen.current = { scope, items, faces };
    if (!was || was.scope !== scope || still()) return;
    for (const move of planFaces(placesOf(was.items), placesOf(items))) {
      if (move.kind === "go") {
        fade(panel, was.faces.get(move.id), move);
        continue;
      }
      const face = faces.get(move.id);
      if (!face) continue;
      if (move.kind === "come")
        play(
          face,
          [
            { scale: 0.6, opacity: 0 },
            { scale: 1, opacity: 1 },
          ],
          { duration: ms.spring, ease: ease.pop },
        );
      else slide(sliding.current, face, move);
    }
  });
}

const facesIn = (panel: HTMLElement) =>
  new Map(
    [...panel.querySelectorAll<HTMLElement>(".bots-face:not([data-ghost])")].map((face) => [
      face.querySelector("[data-bot]")!.getAttribute("data-bot")!,
      face,
    ]),
  );

function slide(sliding: Map<string, Sliding>, face: HTMLElement, { id, columns }: { id: string; columns: number }) {
  const running = sliding.get(id);
  // Eased already, and null once the animation is over.
  const left = running ? running.from * (1 - (running.animation.effect!.getComputedTiming().progress ?? 1)) : 0;
  running?.animation.cancel();
  const from = columns * face.offsetWidth + left;
  const animation = play(face, [{ translate: `${from}px 0` }, { translate: "0 0" }], {
    duration: ms.spring,
    ease: ease.spring,
  })!;
  sliding.set(id, { animation, from });
}

/** A picture of a face that left its line fades where it stood. */
function fade(panel: HTMLElement, face: HTMLElement | undefined, { line, column }: FacePlace) {
  const into = panel.querySelector<HTMLElement>(`[data-line="${CSS.escape(line)}"]`);
  if (!face || !into) return;
  const ghost = face.cloneNode(true) as HTMLElement;
  for (const part of ghost.querySelectorAll("[data-bot], [data-over-bot], [data-stop]"))
    for (const name of ["data-bot", "data-over-bot", "data-stop"]) part.removeAttribute(name);
  ghost.dataset.ghost = "";
  ghost.ariaHidden = "true";
  ghost.inert = true;
  const width = into.offsetWidth / getComputedStyle(into).gridTemplateColumns.split(" ").length;
  Object.assign(ghost.style, { position: "absolute", top: "0", left: `${column * width}px`, width: `${width}px` });
  into.append(ghost);
  play(ghost, [{ opacity: 1 }, { opacity: 0, scale: 0.8 }], { duration: ms.exit, ease: ease.exit })!.onfinish = () =>
    ghost.remove();
}
