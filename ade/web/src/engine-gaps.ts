// Safari 16.4 is the oldest engine the pages run in (ADR 0013). What the code uses from later ones, by the version that
// got it: `toBase64` 18.2, `AbortSignal.any`, `Promise.withResolvers` and `checkVisibility` 17.4, `CSS.highlights` 17.2,
// `URL.canParse` 17.0.

export function toBase64(bytes: Uint8Array) {
  let binary = "";
  for (let index = 0; index < bytes.length; index += 0x8000)
    binary += String.fromCharCode(...bytes.subarray(index, index + 0x8000));
  return btoa(binary);
}

export function anySignal(signals: AbortSignal[]) {
  const any = new AbortController();
  for (const signal of signals) {
    if (signal.aborted) any.abort(signal.reason);
    signal.addEventListener("abort", () => any.abort(signal.reason), { once: true, signal: any.signal });
  }
  return any.signal;
}

export function withResolvers<T>() {
  let resolve!: (value: T | PromiseLike<T>) => void;
  let reject!: (reason?: unknown) => void;
  const promise = new Promise<T>((...both) => ([resolve, reject] = both));
  return { promise, resolve, reject };
}

export function canParse(url: string, base?: string) {
  try {
    new URL(url, base);
    return true;
  } catch {
    return false;
  }
}

function fill(owner: object, name: string, value: unknown) {
  if (!(name in owner)) Object.defineProperty(owner, name, { configurable: true, writable: true, value });
}

fill(Uint8Array.prototype, "toBase64", function (this: Uint8Array) {
  return toBase64(this);
});
fill(AbortSignal, "any", anySignal);
fill(Promise, "withResolvers", withResolvers);
fill(URL, "canParse", canParse);
if (typeof window !== "undefined") {
  fill(Element.prototype, "checkVisibility", function (this: Element) {
    return this.getClientRects().length > 0;
  });
  // The marks do not show there; without these the page would throw.
  fill(CSS, "highlights", new Map());
  fill(window, "Highlight", Set);
}
