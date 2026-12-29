// The pictures behind an empty session, drawn from formulas: each scene says how light a point is, and an 8 by 8 ordered
// dither turns that into cells that are lit or not. No image ships with the app, any size and shape of a pane gets a
// picture made for it, and backdrop.tsx paints the lit cells in the theme's own text color. Nothing here touches the
// DOM, so it is tested without one.
import type { SceneId } from "./backdrops";

/**
 * How light a point is, from 0 up; 1 and more is solid, and less than 0 is open sky, where a star can be. `x` runs from
 * 0 in the middle, `y` from 0 at the top to 1; over a narrow pane it starts below 0.
 */
type Light = (x: number, y: number) => number;

type Scene = {
  /** The picture for a pane `half` heights wide on each side of its middle. */
  light: (half: number) => Light;
  /** How many of ten thousand cells of an unlit sky are stars. */
  stars?: number;
  /** Where the sky ends, from the top; stars are above it. */
  sky?: number;
};

// ---- noise ----------------------------------------------------------------------------------------------------------

const LATTICE = 256;
/** A fixed shuffle of random values: the same scene is the same picture on every device and at every start. */
const VALUES = (() => {
  const values = new Float32Array(LATTICE * LATTICE);
  let seed = 0x2f6e2b1;
  for (let at = 0; at < values.length; at++) {
    seed = (seed + 0x6d2b79f5) | 0;
    let mixed = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    values[at] = ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
  }
  return values;
})();
const valueAt = (column: number, row: number) => VALUES[(row & (LATTICE - 1)) * LATTICE + (column & (LATTICE - 1))]!;

/** Smooth noise from 0 to 1, about one bump to a unit. */
function noise(x: number, y: number): number {
  const column = Math.floor(x);
  const row = Math.floor(y);
  const dx = x - column;
  const dy = y - row;
  const u = dx * dx * (3 - 2 * dx);
  const v = dy * dy * (3 - 2 * dy);
  const top = valueAt(column, row) * (1 - u) + valueAt(column + 1, row) * u;
  const bottom = valueAt(column, row + 1) * (1 - u) + valueAt(column + 1, row + 1) * u;
  return top * (1 - v) + bottom * v;
}

/** Noise with detail at `octaves` sizes, from 0 to 1. */
function cloud(x: number, y: number, octaves: number): number {
  let sum = 0;
  let size = 0.5;
  let all = 0;
  for (let octave = 0; octave < octaves; octave++) {
    sum += noise(x, y) * size;
    all += size;
    size *= 0.5;
    // Turned a little each time, so the lattice does not show.
    const turned = x * 1.6 - y * 1.2;
    y = x * 1.2 + y * 1.6 + 17.3;
    x = turned + 9.1;
  }
  return sum / all;
}

/** Noise with sharp crests, from 0 to 1. */
function crests(x: number, octaves: number, row: number): number {
  let sum = 0;
  let size = 0.5;
  let all = 0;
  for (let octave = 0; octave < octaves; octave++) {
    sum += (1 - Math.abs(noise(x, row + octave * 7.7) * 2 - 1)) * size;
    all += size;
    size *= 0.5;
    x = x * 2.1 + 5.3;
  }
  return sum / all;
}

const clamp = (value: number) => (value < 0 ? 0 : value > 1 ? 1 : value);
/** 0 up to `from`, 1 from `to` on, and smooth between; `from` may be the larger one. */
const step = (from: number, to: number, value: number) => {
  const part = clamp((value - from) / (to - from));
  return part * part * (3 - 2 * part);
};
const bell = (value: number, width: number) => Math.exp(-(value * value) / (width * width));

/** `of`, worked out once for each `x`: a ridge is the same all the way down a picture. */
const once = (of: (x: number) => number) => {
  const known = new Map<number, number>();
  return (x: number) => {
    let value = known.get(x);
    if (value === undefined) known.set(x, (value = of(x)));
    return value;
  };
};

// ---- scenes ---------------------------------------------------------------------------------------------------------
// What each picture is about stands at the sides, mostly the right one: the middle holds the composer, and is dimmed.

const horizon = (half: number): Light => {
  // The limb rises by the same part of the height whatever the width, so the arc always shows.
  const rise = 0.17;
  const radius = (half * half + rise * rise) / (2 * rise);
  const top = 0.655;
  const sunX = half * 0.7;
  const sunY = top + radius - Math.sqrt(radius * radius - sunX * sunX);
  return (x, y) => {
    const dy = y - top - radius;
    const above = Math.hypot(x, dy) - radius;
    const toSun = Math.atan2(x, -dy) * radius - sunX;
    const sun = Math.hypot((x - sunX) * 0.8, (y - sunY) * 1.15);
    const near = Math.exp(-Math.abs(toSun) / (half * 0.4));
    const bloom = 1.7 * bell(sun, 0.043) + 0.5 * Math.exp(-sun / 0.07) + 0.2 * Math.exp(-sun / 0.3);
    if (above >= 0) {
      const air = 0.3 * Math.exp(-above / 0.085) + 0.18 * Math.exp(-above / 0.024);
      return air * (0.45 + 0.85 * near) + 0.6 * near * bell(above, 0.011) + bloom - 0.035;
    }
    const depth = -above;
    // Clouds drawn out along the limb: bright where the sun grazes them, a haze of dots farther off.
    const streak = cloud(toSun * 1.7 + 4.4, depth * 30 - toSun * 0.9, 5);
    const bands = step(0.4, 0.62, streak);
    const grazed = step(-0.22, 0.1, toSun + depth * 1.1) * Math.exp(-Math.abs(toSun) / (half * 0.62));
    const haze = step(0.42, 0.72, cloud(x * 2.3 + 11.4, y * 5.2 + 0.6, 4));
    return (
      0.5 * Math.exp(-depth / 0.014) * (0.35 + near) +
      bands * grazed * 1.55 * Math.exp(-depth / 0.085) +
      bands * 0.2 * Math.exp(-depth / 0.2) +
      0.24 * haze * Math.exp(-depth / 0.26) +
      0.045 +
      bloom * (0.35 + 0.65 * bands)
    );
  };
};

const eclipse = (half: number): Light => {
  const cx = half * 0.62;
  const cy = 0.5;
  const radius = 0.185;
  return (x, y) => {
    const dx = x - cx;
    const dy = y - cy;
    const far = Math.hypot(dx, dy);
    const out = far - radius;
    if (out < -0.004) return 0;
    const ux = dx / far;
    const uy = dy / far;
    // Streamers: noise around the disc, longest along one axis as the sun's own field draws them.
    const rays = cloud(ux * 3.1 + 7, uy * 3.1 + far * 0.7, 4);
    const fine = cloud(ux * 11 + 3, uy * 11 + far * 0.4, 3);
    const reach = 0.075 + 0.26 * step(0.32, 0.72, rays) + 0.07 * Math.abs(ux * 0.94 - uy * 0.34);
    const corona = Math.exp(-out / reach) * (0.42 + 0.55 * fine);
    const ring = 1.15 * Math.exp(-out / 0.011);
    const bead = Math.hypot(dx - radius * 0.72, dy + radius * 0.7);
    return ring + corona * 0.92 + 1.5 * bell(bead, 0.03) + 0.45 * Math.exp(-bead / 0.06) - 0.03;
  };
};

const aurora = (half: number): Light => {
  const curtain = (x: number, y: number, row: number, base: number, tall: number) => {
    const sway = (cloud(x * 1.05 + row * 13, row * 3.1, 2) - 0.5) * 0.5 + Math.sin(x * 2.3 + row * 2.2) * 0.07;
    const up = base + sway - y;
    const rays = step(0.25, 0.8, cloud(x * 10 + row * 31 - up * 1.2, row * 5, 3));
    const lit = up > 0 ? Math.exp(-up / (tall * (0.45 + rays))) * step(-0.01, 0.05, up) : 0;
    const drift = step(0.24, 0.7, noise(x * 1.5 + row * 5.7, row));
    return lit * (0.28 + rays) * drift;
  };
  const ridge = once((x) => 0.94 - 0.16 * crests(x * 1.1 + 3.4, 6, 2.5) + 0.04 * Math.cos((x / half) * 2.4));
  return (x, y) => {
    if (y > ridge(x)) return 0;
    const side = 0.5 + 0.6 * step(0.1, 0.8, Math.abs(x) / half);
    return (
      side *
        (0.95 * curtain(x, y, 1, 0.68, 0.19) +
          0.6 * curtain(x, y, 2, 0.44, 0.13) +
          0.5 * curtain(x, y, 4, 0.56, 0.24)) +
      0.2 * step(0.45, 1, y) -
      0.03
    );
  };
};

const galaxy = (half: number): Light => {
  const cx = half * 0.56;
  const cy = 0.56;
  const turn = -0.42;
  const cos = Math.cos(turn);
  const sin = Math.sin(turn);
  return (x, y) => {
    const dx = x - cx;
    const dy = y - cy;
    const px = dx * cos - dy * sin;
    const py = (dx * sin + dy * cos) / 0.42;
    const far = Math.hypot(px, py);
    const angle = Math.atan2(py, px);
    const wound = angle * 2 - Math.log(far + 0.02) * 5.4;
    const arm = 0.5 + 0.5 * Math.cos(wound);
    const dust = cloud(px * 6.5 + 20, py * 6.5 + 8, 5);
    const arms = Math.pow(arm, 1.25) * step(0.2, 0.66, dust + arm * 0.14);
    const disc = Math.exp(-far / 0.38);
    const lane = 1 - 0.55 * bell(wound - Math.round((wound - 2.1) / (Math.PI * 2)) * Math.PI * 2 - 2.1, 0.5);
    const core = 1.3 * bell(Math.hypot(px, py * 0.62), 0.045) + 0.6 * Math.exp(-Math.hypot(px, py * 0.7) / 0.08);
    return arms * disc * 1.45 * lane + 0.2 * disc + core - 0.05;
  };
};

const nebula = (half: number): Light => {
  return (x, y) => {
    const qx = cloud(x * 1.6 + 4.3, y * 1.6 + 1.1, 3) - 0.5;
    const qy = cloud(x * 1.6 + 8.7, y * 1.6 + 6.2, 3) - 0.5;
    const gas = cloud(x * 2.1 + qx * 3.4 + 2.6, y * 2.1 + qy * 3.4 + 12.4, 5);
    const thread = 1 - Math.abs(cloud(x * 2.6 + qy * 4.2 + 5, y * 2.6 + qx * 4.2 + 3, 4) * 2 - 1);
    // A band of gas crosses from the lower left to the upper right.
    const band = bell(y - 0.58 + (x / half) * 0.2 + qx * 0.5, 0.36);
    const body = step(0.36, 0.78, gas) * (0.3 + 0.62 * band);
    const star = Math.hypot(x - half * 0.68, y - 0.4);
    const spikes = bell(Math.abs(x - half * 0.68) * Math.abs(y - 0.4), 0.00045) * Math.exp(-star / 0.03);
    return (
      body * (0.24 + 0.62 * Math.pow(thread, 5)) * (0.45 + 0.75 * band) +
      1.5 * bell(star, 0.013) +
      0.42 * Math.exp(-star / 0.09) +
      spikes -
      0.035
    );
  };
};

const rings = (half: number): Light => {
  const cx = half * 0.56;
  const cy = 0.58;
  const radius = 0.205;
  const turn = 0.36;
  const cos = Math.cos(turn);
  const sin = Math.sin(turn);
  const flat = 0.27;
  return (x, y) => {
    const dx = x - cx;
    const dy = y - cy;
    const px = dx * cos + dy * sin;
    const py = -dx * sin + dy * cos;
    const far = Math.hypot(dx, dy) / radius;
    const wide = Math.hypot(px, py / flat) / radius;
    let ring = 0;
    if (wide > 1.24 && wide < 2.3) {
      const grooves = 0.55 + 0.45 * noise(wide * 26, 3.3) + 0.2 * noise(wide * 70, 8.1);
      const gap = 1 - 0.93 * bell(wide - 1.93, 0.035);
      const edges = step(1.24, 1.42, wide) * step(2.3, 2.24, wide);
      ring = edges * gap * grooves * (wide > 1.93 ? 0.62 : 0.86);
      // The planet's shadow falls across the far side of the rings.
      const shade = Math.abs(px * 0.86 + py * 0.5) < radius * 0.94 && px > 0 && py < 0;
      if (shade) ring *= 0.12;
    }
    if (far < 1) {
      const nz = Math.sqrt(1 - far * far);
      const lit = clamp((-dx * 0.66 - dy * 0.42) / radius + nz * 0.55);
      const belt = 0.7 + 0.42 * noise(py * 26 + px * px * 9, 1.7) + 0.12 * (cloud(px * 9, py * 40, 3) - 0.5);
      const cast = 1 - 0.72 * bell((py - flat * radius * 0.35) / radius + (px * px) / (radius * radius) / 5, 0.07);
      const globe = Math.pow(lit, 0.9) * belt * cast + 0.02;
      return py > 0 && ring > 0 ? Math.max(ring, globe * 0.25) : globe;
    }
    return ring + 0.16 * Math.exp(-(far - 1) / 0.35) - 0.03;
  };
};

const moon = (half: number): Light => {
  const cx = half * 0.66;
  const cy = 0.62;
  const radius = 0.4;
  // Where the craters are: a crater to a cell of a loose grid, as wide as chance has it.
  const pits = (u: number, v: number, grid: number, row: number) => {
    const column = Math.floor(u * grid);
    const line = Math.floor(v * grid);
    let sum = 0;
    for (let dl = -1; dl <= 1; dl++)
      for (let dc = -1; dc <= 1; dc++) {
        const c = column + dc;
        const l = line + dl;
        const size = 0.12 + 0.3 * valueAt(c * 3 + row, l * 5 + 7);
        const gone = valueAt(c * 7 + 1, l * 3 + row) < 0.42;
        if (gone) continue;
        const ox = u * grid - c - 0.2 - 0.6 * valueAt(c + row, l + 31);
        const oy = v * grid - l - 0.2 - 0.6 * valueAt(c + 53, l + row);
        const far = Math.hypot(ox, oy) / size;
        if (far > 1.35) continue;
        // The wall towards the light is dark and the one across from it is bright.
        const slope = (ox * 0.8 + oy * 0.6) / size;
        sum += far < 1 ? slope * step(1.05, 0.72, far) * 0.75 - 0.06 : 0.2 * step(1.35, 1, far);
      }
    return sum;
  };
  return (x, y) => {
    // Seen in a mirror: the lit side is the one away from the composer.
    const dx = (cx - x) / radius;
    const dy = (y - cy) / radius;
    const far = Math.hypot(dx, dy);
    if (far >= 1) return 0.2 * Math.exp(-(far - 1) / 0.16) * step(1.2, -0.9, dx + dy * 0.5) - 0.02;
    const nz = Math.sqrt(1 - far * far);
    const u = dx / (0.55 + 0.45 * nz) + 3;
    const v = dy / (0.55 + 0.45 * nz) + 3;
    const day = -dx * 0.86 - dy * 0.32 + nz * 0.1;
    const seas = 1 - 0.5 * step(0.5, 0.68, cloud(u * 1.6 + 2, v * 1.6, 4));
    const relief = pits(u, v, 3.2, 11) + 0.75 * pits(u, v, 7.4, 23) + 0.45 * pits(u, v, 15, 5);
    const lit = clamp(day * 1.05 + 0.08);
    return (
      Math.pow(lit, 0.7) * (seas * 0.95 + relief * (0.9 - lit * 0.4)) + 0.022 * step(0.35, 0.65, cloud(u * 3, v * 3, 3))
    );
  };
};

const dunes = (half: number): Light => {
  // From the farthest to the nearest: where the top is, how wide and tall the dune, and how far its crest swings.
  const all = [
    { x: -0.35, y: 0.52, wide: 0.9, tall: 0.1, lean: 0.5, tone: 0.34 },
    { x: 0.72, y: 0.47, wide: 0.62, tall: 0.18, lean: -0.55, tone: 0.5 },
    { x: -0.78, y: 0.56, wide: 0.55, tall: 0.22, lean: 0.7, tone: 0.72 },
    { x: 0.5, y: 0.68, wide: 0.8, tall: 0.24, lean: 0.62, tone: 0.95 },
    { x: -0.4, y: 0.86, wide: 0.75, tall: 0.2, lean: 0.8, tone: 1.1 },
  ];
  const sunX = -half * 0.62;
  return (right, y) => {
    // Seen in a mirror: the sidebar would cover a sun on the left.
    const x = -right;
    const far = Math.hypot(x - sunX, y - 0.22);
    let light = far < 0.05 ? 1.3 : 0.4 * Math.exp(-(far - 0.05) / 0.09) + 0.16 * step(0.05, 0.6, y) - 0.035;
    for (let at = 0; at < all.length; at++) {
      const dune = all[at]!;
      const off = x - dune.x * half;
      const flank = Math.abs(off) / dune.wide;
      const deep = y - dune.y - dune.tall * (Math.pow(1 + flank * flank * 5, 0.5) - 1) * 0.95;
      if (deep < 0) continue;
      // The crest winds down from the top: the side of the sun is lit, and the other falls away into shadow.
      const crest = deep * dune.lean * 1.15 + 0.06 * Math.sin(deep * 12 + at * 1.7) * step(0, 0.16, deep);
      const side = crest - off;
      const wind = cloud(x * 2.4 + at * 9, y * 5, 3);
      const ripples = 0.5 + 0.5 * Math.sin(deep * 150 + off * 26 + wind * 16);
      const lit = step(-0.004, 0.012, side);
      const sunward = 0.4 + 0.4 * Math.exp(-Math.abs(side) / 0.16) + 0.14 * ripples + 0.24 * (wind - 0.5);
      const shade = 0.05 + 0.09 * step(0.02, 0.4, deep) + 0.05 * (wind - 0.5);
      light = dune.tone * (lit * sunward * Math.exp(-deep / 0.62) + (1 - lit) * shade) + 0.02;
    }
    return light;
  };
};

const peaks = (half: number): Light => {
  // Ranges one behind the other: each is dark at its ridge and sinks into the mist that lies before the next.
  const ranges = [
    { base: 0.56, tall: 0.24, wide: 1.9, row: 3.4, rock: 0.2, mist: 0.46 },
    { base: 0.68, tall: 0.3, wide: 1.5, row: 12.9, rock: 0.11, mist: 0.36 },
    { base: 0.82, tall: 0.36, wide: 1.15, row: 7.1, rock: 0.045, mist: 0.24 },
    { base: 1, tall: 0.4, wide: 0.9, row: 21.7, rock: 0, mist: 0.09 },
  ];
  const ridges = ranges.map((range) =>
    once(
      (x) =>
        range.base -
        range.tall *
          (Math.pow(crests(x * range.wide + range.row * 5.1, 6, range.row), 1.7) - 0.3) *
          (0.7 + 0.6 * step(0.1, 0.9, Math.abs(x) / half)),
    ),
  );
  const moonX = half * 0.66;
  const moonY = 0.27;
  return (x, y) => {
    const far = Math.hypot(x - moonX, y - moonY);
    const veil = step(0.45, 0.75, cloud(x * 1.3 + 3, y * 9, 4));
    let light =
      far < 0.085
        ? 1.2 - 0.55 * step(0.48, 0.7, cloud(x * 17 + 1.7, y * 17 + 8, 4))
        : 0.5 * Math.exp(-(far - 0.085) / 0.06) +
          0.2 * Math.exp(-far / 0.4) +
          0.3 * veil * Math.exp(-far / 0.5) +
          0.16 * step(0.2, 0.7, y) -
          0.035;
    const glow = 0.55 + 0.75 * Math.exp(-Math.abs(x - moonX) / (half * 0.6));
    for (let at = 0; at < ranges.length; at++) {
      const range = ranges[at]!;
      const deep = y - ridges[at]!(x);
      if (deep < 0) continue;
      const drift = 0.65 + 0.7 * cloud(x * 1.5 + range.row, y * 6, 3);
      light =
        (range.rock + range.mist * step(0.015, 0.24, deep) * drift + 0.22 * bell(deep, 0.0035) * (range.rock + 0.25)) *
        glow;
    }
    return light;
  };
};

const sea = (half: number): Light => {
  const line = 0.6;
  const cx = half * 0.7;
  const cy = 0.44;
  return (x, y) => {
    const far = Math.hypot(x - cx, y - cy);
    if (y < line) {
      if (far < 0.115) return 1.25 - 0.55 * step(0.5, 0.7, cloud(x * 13, y * 13, 3));
      const strata = step(0.5, 0.78, cloud(x * 1.5 + 6, y * 13, 4));
      return (
        0.55 * Math.exp(-(far - 0.115) / 0.06) +
        0.16 * Math.exp(-(far - 0.115) / 0.26) +
        strata * (0.1 + 0.5 * Math.exp(-far / 0.34)) * step(0.1, 0.5, y) +
        0.12 * Math.exp((y - line) / 0.05) -
        0.03
      );
    }
    const deep = y - line;
    // Nearer water has larger waves: noise laid out in perspective.
    const away = 0.09 / (deep + 0.022);
    const swell = cloud((x - cx) * away * 7 + 3, away * 22, 4);
    const chop = cloud((x - cx) * away * 26, away * 62 + 5, 2);
    const path = bell(x - cx + (swell - 0.5) * 0.16, 0.075 + deep * 0.42);
    const glint = step(0.42, 0.72, swell * 0.6 + chop * 0.4);
    return path * (0.16 + 1.25 * glint) + 0.17 * glint + 0.05 * swell + 0.35 * bell(deep, 0.004) * path;
  };
};

const hole = (half: number): Light => {
  const cx = half * 0.58;
  const cy = 0.55;
  const radius = 0.14;
  const turn = -0.2;
  /** How flat we see the disc. */
  const flat = 0.16;
  const cos = Math.cos(turn);
  const sin = Math.sin(turn);
  return (x, y) => {
    const dx = (x - cx) * cos - (y - cy) * sin;
    const dy = (x - cx) * sin + (y - cy) * cos;
    const far = Math.hypot(dx, dy) / radius;
    // The side of the disc that turns towards us is the brighter one.
    const beam = 1 - 0.5 * clamp((dx / radius) * 0.22 + 0.5) + 0.12;
    const wide = Math.hypot(dx, dy / flat) / radius;
    const swirl = cloud(wide * 4.2, Math.atan2(dy / flat, dx) * 1.1 + wide * 0.5 + 9, 3);
    let front = 0;
    if (wide > 1.22)
      front = Math.exp(-(wide - 1.22) / 1.15) * (0.5 + 1.05 * step(0.3, 0.7, swirl)) * step(1.2, 1.4, wide);
    // Light of the far side of the disc, bent over and under the hole.
    const arch =
      far > 1.05
        ? Math.exp(-(far - 1.05) / 0.3) *
          (0.55 + 0.75 * step(0.3, 0.7, cloud(far * 9, Math.atan2(dy, dx) * 1.6 + 4, 3)))
        : 0;
    const photon = 1.2 * bell(far - 1.06, 0.035);
    const behind = far < 1.02 && dy < 0 ? 0 : 1;
    if (far < 1 && !(front * behind)) return 0;
    const glow = 0.24 * Math.exp(-Math.max(far - 1, 0) / 1.5) * (far > 1 ? 1 : 0);
    return (front * 1.35 * behind + (arch * (dy < 0 ? 0.95 : 0.5) + photon) * (far > 1 ? 1 : 0)) * beam + glow - 0.03;
  };
};

const comet = (half: number): Light => {
  const hx = half * 0.7;
  const hy = 0.68;
  const angle = Math.atan2(-0.46, -half * 1.35);
  const cos = Math.cos(angle);
  const sin = Math.sin(angle);
  return (x, y) => {
    const dx = x - hx;
    const dy = y - hy;
    const along = dx * cos + dy * sin;
    const across = -dx * sin + dy * cos;
    const far = Math.hypot(dx, dy);
    const head = 1.7 * bell(far, 0.03) + 0.55 * Math.exp(-far / 0.05);
    if (along <= 0) return head + 0.12 * Math.exp(-far / 0.13) - 0.03;
    const wide = 0.02 + along * 0.13;
    const strands = cloud(along * 1.4 + 2, (across / wide) * 3.4 + 7, 4);
    const dust = bell(across - along * 0.05 - along * along * 0.07, wide) * Math.exp(-along / (half * 0.72));
    const ion = bell(across + along * 0.055, 0.006 + along * 0.02) * Math.exp(-along / (half * 0.95));
    return (
      head +
      dust * (0.4 + 1.05 * step(0.3, 0.75, strands)) * step(-0.02, 0.05, along) +
      ion * (0.35 + 0.5 * strands) +
      0.12 * Math.exp(-far / 0.13) -
      0.03
    );
  };
};

const silk = (half: number): Light => {
  return (x, y) => {
    const across = Math.abs(x) / half;
    const bend =
      0.34 * Math.sin(x * 1.25 + 0.5) +
      0.15 * Math.sin(x * 2.9 + y * 2.1 + 1.3) +
      0.85 * (cloud(x * 0.9 + 3, y * 0.9 + 2, 2) - 0.5);
    const at = (y * 1.05 + bend) * 5.2;
    const fold = at - Math.floor(at);
    // Each fold swells towards its edge and drops off there onto the next one.
    const sheen = Math.pow(fold, 2.1) * step(1, 0.955, fold);
    const thread = 0.5 + 0.5 * Math.sin(fold * 46 + Math.floor(at) * 2);
    const gloss = step(0.28, 0.74, noise(x * 1.7 + Math.floor(at) * 5.3, Math.floor(at) * 3.1));
    const low = step(-0.1, 0.85, y + across * 0.25);
    return (sheen * (0.3 + 0.8 * gloss) + 0.05 * thread * fold) * low * (0.6 + 0.4 * across);
  };
};

const storm = (half: number): Light => {
  // A gas giant from close by: its limb crosses the lower part, and its belts run along it.
  const radius = 1.5 + half * 0.5;
  const cx = half * 0.34;
  const cy = 0.42 + radius;
  const spotX = half * 0.66;
  const spotY = 0.76;
  return (x, y) => {
    const dx = x - cx;
    const dy = y - cy;
    const above = Math.hypot(dx, dy) - radius;
    if (above > 0) return 0.3 * Math.exp(-above / 0.022) + 0.1 * Math.exp(-above / 0.1) - 0.03;
    const depth = -above;
    const sx = (x - spotX) / 0.2;
    const sy = (y - spotY) / 0.082;
    const spot = Math.hypot(sx, sy);
    const pull = Math.exp(-spot * spot * 0.55);
    // The belts part around the storm and curl into it.
    const lift = depth + 0.085 * Math.tanh(sy * 1.4) * -Math.exp(-(sx * sx) * 0.7 - sy * sy * 0.28);
    const curl = cloud(x * 3.2 + pull * sy * 2.2, lift * 13 - pull * sx * 1.6, 4) - 0.5;
    const fine = cloud(x * 5.5 + 20, lift * 46 + curl * 7, 3);
    const belts = 0.5 + 0.5 * Math.sin(lift * 34 + curl * 5.2 + 0.7);
    const swirl = 0.5 + 0.5 * Math.sin(spot * 8.5 - Math.atan2(sy, sx) * 1.0 + curl * 3);
    const face = belts * 0.6 + fine * 0.55 - 0.12;
    const eye = step(1.25, 0.9, spot);
    const day = 0.3 + 0.75 * step(-half * 0.8, half * 1.05, x);
    const rim = 0.45 * Math.exp(-depth / 0.008);
    return ((face * (1 - eye) + eye * (0.38 + 0.6 * swirl)) * step(0, 0.05, depth) * 0.86 + rim) * day;
  };
};

const forest = (half: number): Light => {
  // Pines row behind row, each row darker than the one behind it and sinking into the mist before it.
  const rows = [
    { base: 0.68, tall: 0.15, grid: 17, tone: 0.2, mist: 0.34, row: 3 },
    { base: 0.8, tall: 0.22, grid: 11, tone: 0.1, mist: 0.3, row: 8 },
    { base: 0.94, tall: 0.32, grid: 7, tone: 0.03, mist: 0.2, row: 11 },
    { base: 1.16, tall: 0.48, grid: 4.6, tone: 0, mist: 0, row: 14 },
  ];
  const pine = (x: number, y: number, tree: (typeof rows)[number]) => {
    const at = Math.floor(x * tree.grid);
    for (let next = at - 1; next <= at + 1; next++) {
      const chance = valueAt(next * 3 + tree.row, tree.row * 5);
      const middle = (next + 0.5 + (valueAt(next + 91, tree.row) - 0.5) * 0.7) / tree.grid;
      const ground = tree.base + (noise(x * 2.2 + tree.row * 9, tree.row) - 0.5) * 0.2;
      const edge = 0.75 + 0.45 * step(0, 1, Math.abs(middle) / half);
      const tip = ground - tree.tall * (0.5 + 0.65 * chance) * edge;
      const down = y - tip;
      if (down < 0) continue;
      const boughs = ((down * tree.grid * 1.9) % 1) * 0.36 + 0.7;
      if (Math.abs(x - middle) < down * 0.23 * boughs + 0.001) return true;
      if (y > ground) return true;
    }
    return false;
  };
  const sunX = half * 0.64;
  return (x, y) => {
    const far = Math.hypot(x - sunX, y - 0.36);
    const shafts = step(0.42, 0.7, cloud(Math.atan2(y - 0.36, x - sunX) * 4.2 + 6, 2.5, 3));
    const glow =
      far < 0.075 ? 1.4 : 0.6 * Math.exp(-(far - 0.075) / 0.085) + 0.3 * Math.exp(-far / 0.42) * (0.6 + 0.8 * shafts);
    const mist = 0.2 * step(0.35, 0.85, y) * (0.5 + cloud(x * 1.7, y * 6 + 3, 4));
    const drift = 0.5 + cloud(x * 2.1 + 9, y * 7, 3);
    let light = glow + mist - 0.03;
    for (const tree of rows) {
      if (pine(x, y, tree))
        light =
          (tree.tone + tree.mist * step(tree.base - tree.tall * 0.7, tree.base + 0.05, y) * drift) *
          (0.5 + 0.9 * Math.exp(-far / 0.4));
    }
    return light;
  };
};

const SCENES: Record<SceneId, Scene> = {
  horizon: { light: horizon, stars: 1.3, sky: 0.62 },
  eclipse: { light: eclipse, stars: 2.2 },
  aurora: { light: aurora, stars: 1.6, sky: 0.6 },
  galaxy: { light: galaxy, stars: 3.2 },
  nebula: { light: nebula, stars: 2.6 },
  hole: { light: hole, stars: 2.4 },
  rings: { light: rings, stars: 2 },
  storm: { light: storm, stars: 1.6, sky: 0.7 },
  moon: { light: moon, stars: 2 },
  comet: { light: comet, stars: 2.6 },
  sea: { light: sea, stars: 1.2, sky: 0.5 },
  peaks: { light: peaks, stars: 1.6, sky: 0.45 },
  dunes: { light: dunes, stars: 1, sky: 0.4 },
  forest: { light: forest },
  silk: { light: silk },
};

// ---- dither ---------------------------------------------------------------------------------------------------------

const GRID = 8;
/** The 8 by 8 Bayer matrix, as the light a cell needs before it is lit. */
const THRESHOLDS = Float32Array.from({ length: GRID * GRID }, (_, at) => {
  let rank = 0;
  const x = at % GRID;
  const y = Math.floor(at / GRID);
  for (let bit = 0; bit < 3; bit++) {
    const right = (x >> bit) & 1;
    const down = (y >> bit) & 1;
    rank = rank * 4 + ((right ^ down) * 2 + down);
  }
  return (rank + 0.5) / (GRID * GRID);
});

/** How strong the faintest lit cell is, and a star. A cell gets stronger with the light, up to solid. */
const FAINT = 118;
/** A pane narrower than this for its height has the picture at its foot, this wide for its height, under more sky. */
const NARROWEST = 1.3;
/** Light is worked out at every `COARSE`th cell and drawn out between: the dither hides the difference. */
const COARSE = 2;

/**
 * The picture `id` in `columns` by `rows` cells: for each cell, row by row, how opaque it is painted, 0 for the ones
 * that are not lit.
 */
export function drawScene(id: SceneId, columns: number, rows: number): Uint8Array<ArrayBuffer> {
  const cells = new Uint8Array(columns * rows);
  if (!cells.length) return cells;
  const scene = SCENES[id];
  const tall = Math.min(rows, columns / NARROWEST);
  const heightOf = (row: number) => 1 - (rows - row - 0.5) / tall;
  const light = scene.light(columns / tall / 2);
  const wide = Math.ceil(columns / COARSE) + 1;
  // Two lines of the coarse grid at a time: the one above the cells being drawn, and the one below.
  let above = new Float32Array(wide);
  let below = new Float32Array(wide);
  const fill = (line: Float32Array, row: number) => {
    const y = heightOf(row);
    for (let at = 0; at < wide; at++) line[at] = light((at * COARSE + 0.5 - columns / 2) / tall, y);
  };
  fill(below, 0);
  const stars = (scene.stars ?? 0) / 10_000;
  const sky = scene.sky ?? 1;
  for (let row = 0; row < rows; row++) {
    const open = heightOf(row) < sky;
    const between = (row % COARSE) / COARSE;
    if (!between) {
      [above, below] = [below, above];
      fill(below, row + COARSE);
    }
    for (let column = 0; column < columns; column++) {
      const at = Math.floor(column / COARSE);
      const part = (column % COARSE) / COARSE;
      const top = above[at]! * (1 - part) + above[at + 1]! * part;
      const bottom = below[at]! * (1 - part) + below[at + 1]! * part;
      const level = top * (1 - between) + bottom * between;
      if (level > THRESHOLDS[(row % GRID) * GRID + (column % GRID)]!) {
        cells[row * columns + column] = Math.round(FAINT + (255 - FAINT) * step(0.3, 1, level));
      } else if (open && level < 0 && valueAt(column * 7 + (row >> 5) * 3, row * 13 + (column >> 5)) < stars) {
        cells[row * columns + column] = FAINT + 60;
      }
    }
  }
  return cells;
}
