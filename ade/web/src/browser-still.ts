import { useEffect, useState } from "react";
import { captureFile } from "./browser-capture";
import { browserCapture } from "./browser-ipc";

/** How long a page may stay over what covers it while its picture is taken. */
const STILL_WAIT_MS = 100;

async function pictureOf(id: string) {
  const url = URL.createObjectURL(captureFile(await browserCapture(id)));
  const image = new Image();
  image.src = url;
  await image.decode();
  return url;
}

const painted = () => new Promise((done) => requestAnimationFrame(() => requestAnimationFrame(done)));

/** The picture that stands in for a page out of sight. One that comes late still shows, unless it was dropped by then. */
export function pageStill(show: (url: string | null) => void, picture = pictureOf) {
  let turn = 0;
  const drop = () => {
    turn++;
    show(null);
  };
  return {
    drop,
    /** Resolves once the picture of tab `id` shows, or after `STILL_WAIT_MS` without it. */
    async take(id: string) {
      drop();
      const mine = turn;
      const taken = picture(id).then(
        (url) => {
          if (mine !== turn) return URL.revokeObjectURL(url);
          show(url);
          return painted();
        },
        // A page that gives no picture leaves its place empty.
        () => undefined,
      );
      await Promise.race([taken, new Promise((done) => setTimeout(done, STILL_WAIT_MS))]);
    },
  };
}

export function usePageStill(id: string) {
  const [url, setUrl] = useState<string | null>(null);
  const [{ take, drop }] = useState(() => pageStill(setUrl));
  useEffect(() => drop, [id, drop]);
  useEffect(() => (url ? () => URL.revokeObjectURL(url) : undefined), [url]);
  return { url, take, drop };
}
