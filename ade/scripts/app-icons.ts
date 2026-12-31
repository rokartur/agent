// Draws every body of `web/src/app-icons.ts` as an Icon Composer document and renders its Liquid Glass into
// `web/public/app-icons`. macOS gives an app's other icons no live glass, only a bitmap of 1.6 MB each, so the
// rendered pictures ship instead, 7 KB each, and the app puts the eyes on them. The document of the icon Agent is built
// with has its eyes and stays in `Icon`: the macOS build compiles it, the other systems take their icons from
// `Icon/export`, and the README shows `site/icon-*.png`.
// Needs Xcode 27 and ImageMagick: `bun scripts/app-icons.ts`.
import { $ } from "bun";
import { mkdtemp, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { drawEyes, eyeColor, placeOf } from "../web/src/app-icon-drawing";
import { ICON_BODIES, ICON_TONES, OWN_ICON, partsOf, type IconDistance, type IconParts } from "../web/src/app-icons";
import { bodyOf, outline, type Drawing } from "../web/src/bots-figures";

/** Bodies drawn anew: one of rays from its middle has no leaf on a stem and no curved horn, which shows at this size. */
const REDRAWN: Partial<Record<Drawing, string>> = {
  bull: "M12 6.7C13.7 6.7 15.2 6.9 16.5 7.3C18.9 6.7 20.5 5 20.9 2.5C21.1 1.5 22.2 1.3 22.7 2.2C24.3 5.2 23.6 9 20.7 11.1C21.3 12.3 21.5 13.6 21.5 15C21.5 19.6 17.5 22.6 12 22.6C6.5 22.6 2.5 19.6 2.5 15C2.5 13.6 2.7 12.3 3.3 11.1C0.4 9 -0.3 5.2 1.3 2.2C1.8 1.3 2.9 1.5 3.1 2.5C3.5 5 5.1 6.7 7.5 7.3C8.8 6.9 10.3 6.7 12 6.7Z",
  sprout:
    "M13.1 7.65C13 6.9 13.1 6.2 13.4 5.6C16.9 6.2 20.3 4.7 21.3 1.3C21.5 0.6 21.1 0.1 20.4 0C16.9 -0.4 13.7 1.2 12.3 4.2C10.9 1.9 8.2 0.8 5.2 1.2C4.5 1.3 4.2 1.8 4.5 2.4C5.6 5.1 8.2 6.4 11.1 5.9C11.2 6.5 11.2 7.1 11.1 7.65C5.9 8 2.4 11.2 2.4 15.2C2.4 19.6 6.4 22.4 12 22.4C17.6 22.4 21.6 19.6 21.6 15.2C21.6 11.2 18.2 8 13.1 7.65Z",
  drop: "M12 0.2C12.7 0.2 13.2 0.6 13.6 1.3C15.4 4.7 20.8 8.6 20.8 14.2C20.8 19 16.9 22.6 12 22.6C7.1 22.6 3.2 19 3.2 14.2C3.2 8.6 8.6 4.7 10.4 1.3C10.8 0.6 11.3 0.2 12 0.2Z",
};

/**
 * Agent's mark, its head with soft corners. The bars are half as wide as in the mark, so the tile shows all three, and
 * the last runs on past the edge it reaches.
 */
const HEAD = "M478 344H590Q634 344 666 374L778 480Q812 512 778 544L666 650Q634 680 590 680H478Z";
const BAR = 46;
const barsOf = (distance: IconDistance) =>
  [BAR, BAR, distance === "far" ? BAR : 120].map((wide, back) => `M${478 - back * BAR} 344v336h${-wide}v-336Z`);

/** Left out, it is on, and the black tile dulls the colors. */
const OPAQUE = { enabled: false, value: 0 };
const color = (hex: string) =>
  `srgb:${[1, 3, 5].map((at) => (Number.parseInt(hex.slice(at, at + 2), 16) / 255).toFixed(5)).join(",")},1`;

async function compose(folder: string, parts: IconParts, withEyes: boolean) {
  const { shape, tone, distance } = parts;
  const body = shape === "agent" ? HEAD : (REDRAWN[shape] ?? outline(bodyOf(shape)));
  const fill = { "linear-gradient": ICON_TONES[tone].map(color) };
  const layer = async (name: string, path: string, paint = "#fff", place = placeOf(parts)) => {
    await Bun.write(
      join(folder, "Assets", `${name}.svg`),
      `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 1024 1024"><path fill="${paint}" transform="${place}" d="${path}"/></svg>\n`,
    );
    return { name, "image-name": `${name}.svg`, glass: true };
  };
  const groups: object[] = [
    {
      layers: [{ ...(await layer("body", body)), fill }],
      specular: true,
      shadow: { kind: "layer-color", opacity: 0.7 },
      translucency: OPAQUE,
    },
  ];
  const eyes = drawEyes(parts);
  if (withEyes)
    groups.unshift({
      layers: [await layer("eyes", eyes.path, eyeColor(tone), eyes.place)],
      shadow: { kind: "neutral", opacity: 0.5 },
      translucency: OPAQUE,
    });
  // One group for all bars, as actool takes no more than four.
  if (shape === "agent")
    groups.push({
      layers: await Promise.all(
        barsOf(distance).map(async (bar, index) => ({
          ...(await layer(`bar${index + 1}`, bar)),
          fill,
          opacity: 0.75 - index * 0.25,
        })),
      ),
      specular: true,
      shadow: { kind: "none", opacity: 0 },
      translucency: OPAQUE,
    });
  await Bun.write(
    join(folder, "icon.json"),
    `${JSON.stringify(
      {
        fill: { solid: color(tone === "black" ? "#ffffff" : "#000000") },
        groups,
        "supported-platforms": { squares: "shared" },
      },
      null,
      2,
    )}\n`,
  );
}

/** Tried again when it hangs, as ictool 27.0 does once in some hundred pictures of 0.2 s. */
async function render(document: string, picture: string, size: number, rendition = "Default", platform = "macOS") {
  const flags = Object.entries({ platform, rendition, width: size, height: size, scale: 1 });
  const options = flags.flatMap(([name, value]) => [`--${name}`, `${value}`]);
  for (let tries = 0; tries < 5; tries++) {
    const run = Bun.spawn([ictool, document, "--export-image", "--output-file", picture, ...options], {
      stdout: "ignore",
      stderr: "pipe",
      timeout: 10_000,
    });
    const [code, trouble] = await Promise.all([run.exited, new Response(run.stderr).text()]);
    if (code === 0) return;
    console.warn(`${document}: ${trouble || "ictool hung"}`);
  }
  throw new Error(`ictool does not render ${document}.`);
}

const xcode = (await $`xcode-select -p`.text()).trim();
const ictool = join(xcode, "../Applications/Icon Composer.app/Contents/Executables/ictool");
const ade = join(import.meta.dir, "..");
const work = await mkdtemp(join(tmpdir(), "app-icons-"));

const out = join(ade, "web/public/app-icons");
await rm(out, { recursive: true, force: true });
await $`mkdir -p ${out}`;
const left = ICON_BODIES.values();
const drawBodies = async () => {
  for (const body of left) {
    const document = join(work, `${body}.icon`);
    const picture = join(work, `${body}.png`);
    await compose(document, partsOf(`${body}-calm`), false);
    // The size it has inside the margin of the 512 pixels that `app-icon.ts` hands to the Dock.
    await render(document, picture, 412);
    // ictool writes Display P3. Read as sRGB its values are a little softer, and those are the colors that were picked.
    await $`magick ${picture} -strip -quality 88 ${join(out, `${body}.webp`)}`;
  }
};
await Promise.all(Array.from({ length: 6 }, drawBodies));

const picture = join(work, "picture.png");
const own = join(ade, "Icon/AppIcon.icon");
await rm(own, { recursive: true, force: true });
await compose(own, partsOf(OWN_ICON), true);
for (const platform of ["iOS", "macOS"])
  for (const rendition of ["Default", "Dark", "ClearLight", "TintedDark"]) {
    await render(own, picture, 1024, rendition, platform);
    const name = `${platform}-${rendition}`.toLowerCase();
    await $`magick ${picture} -strip -depth 8 ${join(ade, "Icon/export", `${name}-1024.png`)}`;
  }
const exported = (name: string) => join(ade, "Icon/export", name);
// What a window shows on Linux, and the program and its windows on Windows.
await $`magick ${exported("macos-default-1024.png")} -resize 256x256 -strip ${exported("window-256.png")}`;
const sizes = [16, 24, 32, 48, 64, 256];
const pictures = await Promise.all(
  sizes.map((size) => $`magick ${exported("macos-default-1024.png")} -resize ${size}x${size} -strip png:-`.quiet().bytes()),
);
// An .ico of PNGs, which magick writes only for the largest: how many, then the size and the place of each.
const table = Buffer.alloc(6 + 16 * sizes.length);
table.writeUInt16LE(1, 2);
table.writeUInt16LE(sizes.length, 4);
let place = table.length;
for (const [index, picture] of pictures.entries()) {
  const at = 6 + 16 * index;
  table.fill(sizes[index]! % 256, at, at + 2);
  table.writeUInt16LE(1, at + 4);
  table.writeUInt16LE(32, at + 6);
  table.writeUInt32LE(picture.length, at + 8);
  table.writeUInt32LE(place, at + 12);
  place += picture.length;
}
await Bun.write(exported("windows.ico"), Buffer.concat([table, ...pictures]));
for (const [name, rendition] of [
  ["light", "Default"],
  ["dark", "Dark"],
] as const) {
  await render(own, picture, 256, rendition);
  await $`magick ${picture} -strip -depth 8 ${join(ade, "../site", `icon-${name}.png`)}`;
}
await rm(work, { recursive: true });
