// The bots' pixel figures: ADE's own drawings of 14 × 14 pixels, so a figure is sharp at 42, 28 and 14 px. `#` takes
// the bot's color and `o` is an eye. A bot's `avatar` number picks the drawing and the color.

export const GRID = 14;

const DRAWINGS = {
  hat: `
....######....
...########...
...########...
.############.
..............
..##########..
.############.
.##ooo##ooo##.
.############.
.############.
...########...
...##....##...
...##....##...
...########...`,
  robot: `
......##......
......##......
..##########..
.############.
.############.
##.oo####oo.##
##.oo####oo.##
.############.
.####....####.
.############.
..##########..
...##....##...
..###....###..
..............`,
  cat: `
.##........##.
.###......###.
.############.
.############.
.##oo####oo##.
.##oo####oo##.
.############.
.#####..#####.
..##########..
...########...
..##########..
..##########..
..##..##..##..
..##..##..##..`,
  ghost: `
....######....
..##########..
.############.
.############.
.##ooo##ooo##.
.##ooo##ooo##.
.############.
.############.
.############.
.############.
.############.
.############.
.##.####.####.
.#...##...##..`,
  octopus: `
....######....
..##########..
.############.
.############.
.##oo####oo##.
.##oo####oo##.
.############.
..##########..
.############.
##.##.##.##.##
#..#..##..#..#
#.##.#..#.##.#
..#..#..#..#..
.##.##..##.##.`,
  fox: `
##..........##
###........###
####......####
##############
##############
.##oo####oo##.
.##oo####oo##.
.############.
..##########..
...########...
....######....
.....####.....
......##......
..............`,
  crab: `
##..........##
#.#........#.#
###........###
.##..####..##.
..##########..
.############.
.##oo####oo##.
.##oo####oo##.
.############.
..##########..
.############.
##.##....##.##
#..#......#..#
..##......##..`,
  rocket: `
......##......
.....####.....
....######....
...########...
...########...
...#oo##oo#...
...#oo##oo#...
...########...
..##########..
.############.
.############.
.##.######.##.
.#...####...#.
......##......`,
  frog: `
..###....###..
.#####..#####.
.#ooo#..#ooo#.
.#ooo####ooo#.
.############.
##############
##############
##..........##
##############
.############.
..##########..
.####....####.
####......####
..............`,
  bunny: `
..##......##..
..##......##..
..###....###..
..###....###..
..##########..
.############.
.##oo####oo##.
.##oo####oo##.
.############.
.#####..#####.
..##########..
...########...
..###....###..
..............`,
  invader: `
..#........#..
...#......#...
..##########..
.############.
.##oo####oo##.
###oo####oo###
##############
##############
#.##########.#
#.##########.#
#.##......##.#
...###..###...
...###..###...
..............`,
  owl: `
.##........##.
.############.
.############.
.#ooo####ooo#.
.#ooo####ooo#.
.############.
.#####..#####.
.############.
##############
##############
##############
.############.
...##....##...
..###....###..`,
  whale: `
.....#..#.....
......##......
......##......
..########....
.##########..#
############.#
##oo########.#
##oo##########
##############
.############.
..##########..
...#######....
....##.##.....
..............`,
  bee: `
...#......#...
....#....#....
.....####.....
####.####.####
##############
##############
.##oo####oo##.
.##oo####oo##.
..############
..............
..##########..
..............
...########...
.....####.....`,
  camera: `
....####......
...######.....
###########...
###########.##
###########.##
#oo###oo######
#oo###oo######
###########.##
###########.##
###########...
..##...##.....
..##...##.....
.###...###....
..............`,
  bull: `
.##........##.
##..........##
##..........##
###.######.###
.############.
..##########..
.############.
.##oo####oo##.
.##oo####oo##.
..##########..
..###....###..
..##########..
...########...
...##....##...`,
} as const;

export type Drawing = keyof typeof DRAWINGS;
export const DRAWING_NAMES = Object.keys(DRAWINGS) as Drawing[];
/** By name, in both themes: enough contrast with a white and with a near-black panel. */
export const FIGURE_COLORS = {
  violet: "#7a5cde",
  pink: "#d9587c",
  orange: "#d6843a",
  purple: "#9258d4",
  teal: "#3c988b",
  red: "#d4603e",
  magenta: "#cc5091",
  blue: "#4676d6",
  amber: "#bd852a",
  green: "#4a9a50",
} as const;
export type FigureColor = keyof typeof FIGURE_COLORS;
export const COLOR_NAMES = Object.keys(FIGURE_COLORS) as FigureColor[];

/** The drawing and color of a bot's number. */
export function figureOf(avatar: number): { drawing: Drawing; color: FigureColor } {
  const number = Math.abs(Math.trunc(avatar)) || 0;
  return {
    drawing: DRAWING_NAMES[number % DRAWING_NAMES.length]!,
    color: COLOR_NAMES[Math.floor(number / DRAWING_NAMES.length) % COLOR_NAMES.length]!,
  };
}

/** The number of a chosen drawing and color; never 0, which lets Rust pick one. */
export function avatarOf(drawing: Drawing, color: FigureColor): number {
  const number = DRAWING_NAMES.indexOf(drawing) + DRAWING_NAMES.length * COLOR_NAMES.indexOf(color);
  return number || DRAWING_NAMES.length * COLOR_NAMES.length;
}

const paths = new Map<string, string>();

/** The pixels of `mark` as one SVG path, a run of them at a time. */
export function pixels(drawing: Drawing, mark: "#" | "o"): string {
  const key = drawing + mark;
  let path = paths.get(key);
  if (path === undefined) {
    path = "";
    const rows = DRAWINGS[drawing].trim().split("\n");
    for (const [y, row] of rows.entries())
      for (const run of row.matchAll(mark === "#" ? /#+/g : /o+/g))
        path += `M${run.index} ${y}h${run[0].length}v1h-${run[0].length}z`;
    paths.set(key, path);
  }
  return path;
}

/** The rows of a drawing, for the test that every one fills the grid. */
export const drawingRows = (drawing: Drawing) => DRAWINGS[drawing].trim().split("\n");
