export const defaultSnapshotShortcut = ["ShiftLeft", "ShiftRight"];
export function snapshotModifier(code: string) {
  return /^(Shift|Control|Alt|Meta)(Left|Right)$/.test(code);
}
export type SnapPreferences = {
  snapShotEnabled: boolean;
  snapShotShortcut: string[];
  snapShotIncludeAccessibility: boolean;
  snapShotPlaySound: boolean;
  snapShotSound: "soft-pop" | "camera-shutter";
  snapShotFlash: boolean;
  snapShotAnimations: boolean;
};
const KEY = "ade.snapshots.v1";
let fallback: SnapPreferences | undefined;
export function snapshotPreferences(): SnapPreferences {
  if (fallback) return fallback;
  let saved: Partial<SnapPreferences> = {};
  try {
    saved = JSON.parse(localStorage.getItem(KEY) ?? "{}") ?? {};
  } catch {
    /* Storage is optional. */
  }
  const pair = saved.snapShotShortcut;
  const valid =
    Array.isArray(pair) &&
    pair.length === 2 &&
    pair[0] !== pair[1] &&
    pair.every((key) => typeof key === "string" && snapshotModifier(key));
  return {
    snapShotEnabled: saved.snapShotEnabled === true && valid,
    snapShotShortcut: valid ? pair : defaultSnapshotShortcut,
    snapShotIncludeAccessibility: saved.snapShotIncludeAccessibility !== false,
    snapShotSound: saved.snapShotSound === "camera-shutter" ? "camera-shutter" : "soft-pop",
    snapShotPlaySound: saved.snapShotPlaySound !== false,
    snapShotFlash: saved.snapShotFlash !== false,
    snapShotAnimations: saved.snapShotAnimations !== false,
  };
}
export function updateSnapshotPreferences(changes: Partial<SnapPreferences>) {
  const next = { ...snapshotPreferences(), ...changes };
  try {
    localStorage.setItem(KEY, JSON.stringify(next));
    fallback = undefined;
  } catch {
    fallback = next;
  }
  return next;
}

/** Start the cue in the user gesture, once. No sound is played by the result or error path. */
export function snapshotSound(prefs: SnapPreferences) {
  if (!prefs.snapShotPlaySound) return;
  let context: AudioContext | undefined;
  try {
    context = new AudioContext();
    const pop = prefs.snapShotSound === "soft-pop";
    const length = pop ? 0.12 : 0.18;
    const buffer = context.createBuffer(1, Math.ceil(context.sampleRate * length), context.sampleRate);
    const samples = buffer.getChannelData(0);
    for (let i = 0; i < samples.length; i++) {
      const t = i / context.sampleRate;
      if (pop) {
        samples[i] = 0.19 * Math.sin(2 * Math.PI * (530 * t + 1900 * t * t)) * Math.min(1, t * 480) * Math.exp(-t * 48);
      } else {
        const dt = t < 0.074 ? t : t - 0.074;
        const noise = Math.random() * 2 - 1;
        samples[i] =
          (0.16 * noise + 0.08 * Math.sin(2 * Math.PI * (t < 0.074 ? 1110 : 690) * dt)) *
          Math.min(1, dt * 2400) *
          Math.exp(-dt * 108);
      }
    }
    const cue = context.createBufferSource();
    cue.buffer = buffer;
    cue.connect(context.destination);
    cue.onended = () => void context?.close().catch(() => {});
    cue.start();
  } catch {
    void context?.close().catch(() => {});
  }
}

/** The thumbnail is short lived. Do not retain the captured image in storage or browser history. */
export function flySnapshot(file: File, target: HTMLElement | null) {
  if (!target || !target.isConnected || window.matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const image = new Image();
  image.alt = "";
  image.setAttribute("aria-hidden", "true");
  image.dataset.snapshotAnimation = "";
  const url = URL.createObjectURL(file);
  const clear = () => {
    image.remove();
    URL.revokeObjectURL(url);
  };
  image.onerror = clear;
  image.onload = () => {
    if (!target.isConnected || !image.animate) {
      clear();
      return;
    }
    const end = target.getBoundingClientRect();
    const x = end.left + Math.min(end.width / 2, 80) - window.innerWidth / 2;
    const y = end.top + end.height / 2 - window.innerHeight / 2;
    image.style.cssText =
      "position:fixed;pointer-events:none;left:50%;top:50%;max-width:min(36vw,360px);max-height:30vh;border-radius:9px;box-shadow:0 6px 26px #0004;z-index:2147483646";
    document.body.append(image);
    const from = "translate(-50%, -50%)";
    try {
      image
        .animate(
          [
            { transform: from + " scale(.84)", opacity: 0 },
            { transform: from, opacity: 1, offset: 0.21 },
            { transform: from + " translate(" + x + "px," + y + "px) scale(.16)", opacity: 0 },
          ],
          { duration: 420, easing: "cubic-bezier(.25,.68,.33,1)" },
        )
        .finished.then(clear, clear);
    } catch {
      clear();
    }
  };
  image.src = url;
}
