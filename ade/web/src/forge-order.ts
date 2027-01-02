// Whether what was said on a pull request reads newest first: one choice for its timeline and its comments, kept for
// every pull request and over a restart, as in T3 Code.
import { useSyncExternalStore } from "react";

const KEY = "ade:forge-comment-order";
const listeners = new Set<() => void>();
let newest = saved();

function saved() {
  try {
    return localStorage.getItem(KEY) !== "oldest";
  } catch {
    return true;
  }
}

export const newestFirst = () => newest;

export function turnOrder() {
  newest = !newest;
  try {
    localStorage.setItem(KEY, newest ? "newest" : "oldest");
  } catch {
    // A blocked store keeps the order while the page stays open.
  }
  for (const listener of listeners) listener();
}

function subscribe(listener: () => void) {
  listeners.add(listener);
  return () => void listeners.delete(listener);
}

export const useNewestFirst = () => useSyncExternalStore(subscribe, newestFirst, newestFirst);
