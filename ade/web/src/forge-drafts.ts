// The review being written for a pull request: its line comments and its text. They outlive the page they were typed
// on (another tab, another session, a restart) and leave only once the host took them: what a failed send held stays,
// as does what was typed while a send was on its way. A private session's drafts are its own and stay in memory.
import type { DiffComment } from "@rokartur/ui/diff-review";
import { useSyncExternalStore } from "react";

export const REVIEW_DRAFTS_STORAGE_KEY = "ade:forge-review-drafts:v1";
export type ReviewDraft = { comments: DiffComment[]; text: string };

type Storage = { getItem(key: string): string | null; setItem(key: string, value: string): void };
const EMPTY: ReviewDraft = { comments: [], text: "" };

const isComment = (value: unknown): value is DiffComment => {
  const comment = value as Partial<DiffComment> | null;
  return (
    typeof comment === "object" &&
    comment !== null &&
    typeof comment.id === "string" &&
    typeof comment.path === "string" &&
    typeof comment.text === "string" &&
    typeof comment.lines?.end === "number"
  );
};

export function createReviewDrafts(storage: () => Storage | null) {
  let drafts: Map<string, ReviewDraft> | undefined;
  const listeners = new Set<() => void>();

  function all() {
    if (drafts) return drafts;
    drafts = new Map();
    try {
      const kept: unknown = JSON.parse(storage()?.getItem(REVIEW_DRAFTS_STORAGE_KEY) ?? "null");
      for (const [key, value] of Object.entries((kept as Record<string, Partial<ReviewDraft>> | null) ?? {})) {
        const comments = Array.isArray(value?.comments) ? value.comments.filter(isComment) : [];
        const text = typeof value?.text === "string" ? value.text : "";
        if (comments.length > 0 || text) drafts.set(key, { comments, text });
      }
    } catch {
      // Storage can be blocked or hold another version's value: drafts are then kept from now on.
    }
    return drafts;
  }

  return {
    get: (key: string): ReviewDraft => all().get(key) ?? EMPTY,
    set(key: string, change: Partial<ReviewDraft>) {
      const next = { ...(all().get(key) ?? EMPTY), ...change };
      if (next.comments.length > 0 || next.text) all().set(key, next);
      else all().delete(key);
      try {
        storage()?.setItem(REVIEW_DRAFTS_STORAGE_KEY, JSON.stringify(Object.fromEntries(all())));
      } catch {
        // As above: the drafts then last as long as the window.
      }
      for (const listener of listeners) listener();
    },
    subscribe(listener: () => void) {
      listeners.add(listener);
      return () => void listeners.delete(listener);
    },
  };
}

/**
 * `now` without what the host took: the comments sent, and the text unless it was edited meanwhile. A host that takes
 * a review one part at a time may have stopped after `posted` of them, the comments first and then the text.
 */
export function withoutSent(now: ReviewDraft, sent: ReviewDraft, posted = Infinity): ReviewDraft {
  const parts = sent.comments.filter((comment) => comment.text.trim());
  const ids = new Set((posted === Infinity ? sent.comments : parts.slice(0, posted)).map((comment) => comment.id));
  return {
    comments: now.comments.filter((comment) => !ids.has(comment.id)),
    text: posted > parts.length && now.text === sent.text ? "" : now.text,
  };
}

const shared = createReviewDrafts(() => (typeof window === "undefined" ? null : window.localStorage));
const secret = createReviewDrafts(() => null);

/**
 * The draft of `page`, a pull request's address, and how to change it. Ordinary sessions share one for each pull
 * request. A private session, named in `privateTo`, neither shows its draft to another session nor changes theirs.
 */
export function useReviewDraft(page: string, privateTo?: string) {
  const [drafts, key] = privateTo === undefined ? [shared, page] : [secret, `${privateTo} ${page}`];
  const draft = useSyncExternalStore(
    drafts.subscribe,
    () => drafts.get(key),
    () => drafts.get(key),
  );
  return {
    draft,
    change: (change: Partial<ReviewDraft>) => drafts.set(key, change),
    sent: (what: ReviewDraft, posted?: number) => drafts.set(key, withoutSent(drafts.get(key), what, posted)),
  };
}
