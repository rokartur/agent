import { useEffect, useLayoutEffect, useRef } from "react";
import { ease, ms, play, still } from "./motion";

type Options<Item> = {
  /** Undefined for an item that is no row, as a spacer. */
  key: (item: Item) => string | undefined;
  /** Where the row lies in its container and how high it is, from the virtualizer. Without them they are read from the
   * page: for short lists that draw every row. */
  start?: (item: Item, index: number) => number;
  size?: (item: Item, index: number) => number;
  /** Another value says that this is another list: a filter, another project. Nothing moves then. */
  scope?: string;
  /** Asked once something changed: false puts the rows in their places at once. */
  when?: () => boolean;
  /** A row the user has just dropped at its place: it is there already, only the others glide. */
  dropped?: (key: string) => boolean;
};

/**
 * Rows glide to their places, arrive and leave when their list changes, and never because it is scrolled.
 * Each row has `data-item-key`, and their container is positioned.
 */
export function useListMotion<Item>(
  scroller: HTMLElement | null,
  items: readonly Item[],
  { key, start, size, scope, when, dropped }: Options<Item>,
) {
  // Read while rendering: the virtualizer measures new rows before the effect runs, and what it says then is not drawn.
  const listed = items.flatMap((item, index) => {
    const id = key(item);
    return id === undefined
      ? []
      : [{ key: id, start: start?.(item, index) ?? 0, size: size?.(item, index) ?? 0, drawn: false }];
  });
  const seen = useRef<{ scope?: string; places: Place[]; container?: HTMLElement } | null>(null);
  const rows = useRef(new Map<string, Row>());
  const moving = useRef(new Map<string, Moving>());
  const ghosts = useRef(new Map<string, Moving>());
  const scrollTop = useRef(0);

  useLayoutEffect(() => {
    if (!scroller) return;
    if (!scroller.clientHeight) {
      stop(moving.current, ghosts.current);
      seen.current = null;
      return;
    }
    const before = seen.current?.scope === scope ? seen.current?.places : undefined;
    const oldRows = rows.current;
    const same =
      !!start &&
      before?.length === listed.length &&
      listed.every((place, index) => place.key === before[index]!.key && place.start === before[index]!.start);
    rows.current = readRows(scroller, listed, before, oldRows, { same, fromPage: !start });
    const container = [...rows.current.values()][0]?.element.parentElement ?? seen.current?.container;
    seen.current = { scope, places: listed, container };
    // What moved the scroll position within this very change: the list got shorter, or the virtualizer held the view.
    const shift = scroller.scrollTop - scrollTop.current;
    scrollTop.current = scroller.scrollTop;
    if (same) return;
    if (!before || !container?.isConnected || still()) return stop(moving.current, ghosts.current);

    const top = scroller.getBoundingClientRect().top - container.getBoundingClientRect().top;
    const plan = planMotion(
      before,
      listed,
      { top, bottom: top + scroller.clientHeight, shift },
      posesOf(ghosts.current, moving.current),
      posesOf(ghosts.current),
    );
    if (!plan || (when && !when())) return stop(moving.current, ghosts.current);

    const old = new Map(before.map((place) => [place.key, place]));
    for (const [id, each] of moving.current) if (!rows.current.has(id)) finish(moving.current, id, each);
    // The copy of a row that is back goes. One that jumped is seen at both places.
    for (const [id, each] of ghosts.current)
      if (rows.current.has(id) && !moving.current.has(id)) finish(ghosts.current, id, each);
    for (const move of plan) {
      if (dropped?.(move.key)) continue;
      if (move.kind === "move" || move.kind === "come") {
        run(moving.current, rows.current.get(move.key)!.element, move);
        continue;
      }
      const ghost = ghostOf(oldRows.get(move.key)!, old.get(move.key)!);
      container.append(ghost);
      run(ghosts.current, ghost, move);
    }
  });

  useEffect(() => {
    if (!scroller) return;
    const scrolled = () => (scrollTop.current = scroller.scrollTop);
    scroller.addEventListener("scroll", scrolled, { passive: true });
    return () => scroller.removeEventListener("scroll", scrolled);
  }, [scroller]);

  useEffect(() => {
    const [live, gone] = [moving.current, ghosts.current];
    return () => stop(live, gone);
  }, []);
}

/** Further than this a row does not jump over others in sight. */
const FAR = 400;
/** Rows this near to the view move too. */
const NEAR = 100;
const MAX_CHANGES = 40;
const MAX_ENTRY = 24;

/** Where a row lies in its list. `drawn` rows are in the page, and their size is the measured one. */
export type Place = { key: string; start: number; size: number; drawn: boolean };
/** How far from its place a row is seen, and how opaque. */
export type Pose = { y: number; opacity: number };
/** `go` and `push` are of rows that are no longer in the page: a copy fades out where the row was, or is pushed out of
 * sight with those around it. Their poses count from the old place, the others' from the new one. */
export type Move = { key: string; kind: "move" | "come" | "go" | "push"; from: Pose; to: Pose };

const AT_HOME: Pose = { y: 0, opacity: 1 };

/**
 * What moves when a list goes from `before` to `after`; null when so much of it is new that nothing should.
 * `shift`: how far the scroll position went with the change. `poses`: the rows a change before this one still moves,
 * against the place they go to. `ghosts`: the rows that still fade out.
 */
export function planMotion(
  before: readonly Place[],
  after: readonly Place[],
  view: { top: number; bottom: number; shift: number },
  poses: ReadonlyMap<string, Pose> = new Map(),
  ghosts: ReadonlyMap<string, Pose> = new Map(),
): Move[] | null {
  const was = new Map(before.map((place) => [place.key, place]));
  const is = new Map(after.map((place) => [place.key, place]));
  const height = view.bottom - view.top;
  const passes = (start: number, size: number, y: number) =>
    start + Math.max(y, 0) + size >= view.top - NEAR && start + Math.min(y, 0) <= view.bottom + NEAR;
  const moves: Move[] = [];

  // Only the guessed sizes of rows out of sight became real ones: what moves already goes on to the right place.
  if (!isChange(before, after)) {
    for (const { key, start, drawn } of after) {
      const pose = poses.get(key);
      const old = was.get(key)!;
      if (drawn && pose && old.start !== start)
        moves.push({ key, kind: "move", from: { ...pose, y: pose.y + old.start - start }, to: AT_HOME });
    }
    return moves;
  }

  let changes = 0;
  for (const old of before) {
    const now = is.get(old.key);
    if (!old.drawn || now?.drawn) continue;
    const pose = poses.get(old.key) ?? AT_HOME;
    const from = { ...pose, y: pose.y + view.shift };
    if (!passes(old.start + from.y, old.size, 0)) continue;
    const pushed = now && now.start - old.start;
    if (pushed && Math.abs(pushed) <= height)
      moves.push({ key: old.key, kind: "push", from, to: { y: pushed, opacity: 1 } });
    else moves.push({ key: old.key, kind: "go", from, to: { y: from.y, opacity: 0 } });
    if (!now) changes++;
  }

  const jumped = jumpsOf(before, after, was, is);
  for (const { key, start, size, drawn } of after) {
    if (!drawn || !size) continue;
    const old = was.get(key);
    if (!old) {
      if (!passes(start, size, 0)) continue;
      changes++;
      const opacity = ghosts.get(key)?.opacity ?? 0;
      moves.push({
        key,
        kind: "come",
        from: { y: -Math.min(size, MAX_ENTRY) * (1 - opacity), opacity },
        to: AT_HOME,
      });
      continue;
    }
    // One that is on its way to this very place goes on.
    if (old.drawn && old.start + view.shift === start) continue;
    const pose = poses.get(key) ?? AT_HOME;
    const y = old.start + view.shift + pose.y - start;
    if (!y || !passes(start, size, y)) continue;
    const far = Math.abs(y);
    // One that jumps over others fades out here and in there. Those that others push go together, or from beyond the view.
    if (far > FAR && jumped.has(key)) {
      const from = { ...pose, y: pose.y + view.shift };
      if (old.drawn && passes(old.start + from.y, old.size, 0))
        moves.push({ key, kind: "go", from, to: { y: from.y, opacity: 0 } });
      moves.push({ key, kind: "come", from: { y: 0, opacity: 0 }, to: AT_HOME });
    } else if (far <= height) moves.push({ key, kind: "move", from: { ...pose, y }, to: AT_HOME });
    else moves.push({ key, kind: "come", from: { y: Math.sign(y) * FAR, opacity: 0 }, to: AT_HOME });
  }
  return changes > MAX_CHANGES ? null : moves;
}

function isChange(before: readonly Place[], after: readonly Place[]) {
  return (
    before.length !== after.length ||
    after.some((now, index) => {
      const old = before[index]!;
      return old.key !== now.key || (old.drawn && now.drawn && old.size !== now.size);
    })
  );
}

/** The rows that have other neighbors on both sides than they had, among the rows that stay. */
function jumpsOf(
  before: readonly Place[],
  after: readonly Place[],
  was: ReadonlyMap<string, Place>,
  is: ReadonlyMap<string, Place>,
) {
  const old = before.filter(({ key }) => is.has(key)).map(({ key }) => key);
  const now = after.filter(({ key }) => was.has(key)).map(({ key }) => key);
  const at = new Map(old.map((key, index) => [key, index]));
  return new Set(
    now.filter((key, index) => old[at.get(key)! - 1] !== now[index - 1] && old[at.get(key)! + 1] !== now[index + 1]),
  );
}

type Row = { element: HTMLElement; left: number; width: number };

/** The rows in the page, and what is real of `listed` written into it. */
function readRows(
  scroller: HTMLElement,
  listed: Place[],
  before: Place[] | undefined,
  old: Map<string, Row>,
  { same, fromPage }: { same: boolean; fromPage: boolean },
) {
  const byKey = new Map(listed.map((place) => [place.key, place]));
  const past = new Map(before?.map((place) => [place.key, place]));
  const rows = new Map<string, Row>();
  for (const element of scroller.querySelectorAll<HTMLElement>("[data-item-key]")) {
    const place = byKey.get(element.dataset.itemKey!);
    if (!place) continue;
    place.drawn = true;
    const known = past.get(place.key);
    const row = old.get(place.key);
    if (same && known?.drawn && row?.element === element) {
      place.size = known.size;
      rows.set(place.key, row);
      continue;
    }
    place.size = element.offsetHeight;
    if (fromPage) {
      const container = element.parentElement!;
      place.start = element.offsetTop - (element.offsetParent === container ? 0 : container.offsetTop);
    }
    if (known?.drawn && known.size !== place.size && resizesItself(element)) known.size = place.size;
    rows.set(place.key, { element, left: element.offsetLeft, width: element.offsetWidth });
  }
  return rows;
}

/** A row whose own height runs through a transition moves its neighbors in each frame already. */
const resizesItself = (row: HTMLElement) =>
  row
    .getAnimations({ subtree: true })
    .some((each) => each instanceof CSSTransition && /height|padding|margin/.test(each.transitionProperty));

type Moving = { animation: Animation; move: Move; element: HTMLElement };

const TIMING = {
  move: { duration: ms.spring, ease: ease.spring },
  push: { duration: ms.spring, ease: ease.spring },
  come: { duration: ms.standard, ease: ease.enter },
  go: { duration: ms.exit, ease: ease.exit },
};

function run(of: Map<string, Moving>, element: HTMLElement, move: Move) {
  const running = of.get(move.key);
  if (running) finish(of, move.key, running);
  const frame = ({ y, opacity }: Pose) => ({ translate: `0 ${y}px`, opacity });
  const animation = play(element, [frame(move.from), frame(move.to)], TIMING[move.kind])!;
  const started = { animation, move, element };
  of.set(move.key, started);
  animation.onfinish = () => finish(of, move.key, started);
}

/** Takes the move away, and with it the copy of a row that is not in the page. */
function finish(of: Map<string, Moving>, key: string, { animation, move, element }: Moving) {
  animation.onfinish = null;
  animation.cancel();
  if (move.kind === "go" || move.kind === "push") element.remove();
  of.delete(key);
}

function stop(...all: Map<string, Moving>[]) {
  for (const of of all) for (const [key, each] of of) finish(of, key, each);
}

/** Where the rows of `all` are right now, against where they go. */
function posesOf(...all: Map<string, Moving>[]) {
  const poses = new Map<string, Pose>();
  for (const of of all)
    for (const [key, { animation, move }] of of) {
      // Eased already, and null once the animation is over.
      const progress = animation.effect?.getComputedTiming().progress ?? 1;
      const left = 1 - progress;
      poses.set(key, {
        y: (move.from.y - move.to.y) * left,
        opacity: move.to.opacity + (move.from.opacity - move.to.opacity) * left,
      });
    }
  return poses;
}

const IDENTITY = ["data-item-key", "data-index", "data-session", "data-testid"];

/** A picture of a row that left the page, at the place it had. */
export function ghostOf({ element, left, width }: Row, { start, size }: Pick<Place, "start" | "size">) {
  const ghost = element.cloneNode(true) as HTMLElement;
  for (const part of [ghost, ...ghost.querySelectorAll("*")]) {
    for (const name of IDENTITY) part.removeAttribute(name);
    // A gradient inside an SVG is found by its id.
    if (!(part instanceof SVGElement)) part.removeAttribute("id");
  }
  ghost.dataset.ghost = "";
  ghost.ariaHidden = "true";
  ghost.inert = true;
  Object.assign(ghost.style, {
    position: "absolute",
    top: `${start}px`,
    left: `${left}px`,
    width: `${width}px`,
    height: `${size}px`,
    margin: "0",
    transform: "none",
    pointerEvents: "none",
  });
  return ghost;
}
