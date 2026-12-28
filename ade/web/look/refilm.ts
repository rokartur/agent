// Compares the frames that are there again: bun look/refilm.ts name[,name]
import { compareFrames } from "./frames";
import { PIECES, steps } from "./steps";
import { FRAMES } from "./web-clock";

for (const name of PIECES)
  for (const step of ["rest", ...Object.keys((await steps(name)).then ?? {})]) compareFrames(`motion-${name}-${step}`, FRAMES);
