// What is being written for a host: the comment or the review of a pull request or issue, with its line comments, a new
// text for what is already there, and a new issue. They outlive the page they were typed on (another tab, another
// session, a restart) and leave only once the host took them: what a failed send held stays. A private session's drafts
// are its own and stay in memory.
import type { DiffComment } from "@rokartur/ui/diff-review";
import { useQueryClient } from "@tanstack/react-query";
import { useSyncExternalStore } from "react";
import type { SessionInfo } from "./ipc";

export const REVIEW_DRAFTS_STORAGE_KEY = "ade:forge-review-drafts:v1";
export const ISSUE_DRAFTS_STORAGE_KEY = "ade:forge-issue-drafts:v1";
export const EDIT_DRAFTS_STORAGE_KEY = "ade:forge-edit-drafts:v1";
export type ReviewDraft = { comments: DiffComment[]; text: string };
export type IssueDraft = { title: string; body: string; template: string; labels: string[] };
/** `text` is undefined while nothing is edited: an emptied description is an edit too. `from` is what the host had then. */
export type EditDraft = { text: string | undefined; from: string };

type Storage = { getItem(key: string): string | null; setItem(key: string, value: string): void };
/** One kind of draft: where it is kept, and what the store holds of it, or null when that is nothing. */
type Shape<Draft> = { key: string; empty: Draft; read: (kept: Partial<Record<keyof Draft, unknown>>) => Draft | null };

const text = (value: unknown) => (typeof value === "string" ? value : "");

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

const REVIEW: Shape<ReviewDraft> = {
  key: REVIEW_DRAFTS_STORAGE_KEY,
  empty: { comments: [], text: "" },
  read(kept) {
    const comments = Array.isArray(kept.comments) ? kept.comments.filter(isComment) : [];
    return comments.length > 0 || kept.text ? { comments, text: text(kept.text) } : null;
  },
};
const ISSUE: Shape<IssueDraft> = {
  key: ISSUE_DRAFTS_STORAGE_KEY,
  empty: { title: "", body: "", template: "", labels: [] },
  read({ title, body, template, labels }) {
    const names = Array.isArray(labels) ? labels.filter((label) => typeof label === "string") : [];
    if (!title && !body && !template && names.length === 0) return null;
    return { title: text(title), body: text(body), template: text(template), labels: names };
  },
};
const EDIT: Shape<EditDraft> = {
  key: EDIT_DRAFTS_STORAGE_KEY,
  empty: { text: undefined, from: "" },
  read: (kept) => (typeof kept.text === "string" ? { text: kept.text, from: text(kept.from) } : null),
};
export const createReviewDrafts = (storage: () => Storage | null) => createDrafts(REVIEW, storage);
export const createIssueDrafts = (storage: () => Storage | null) => createDrafts(ISSUE, storage);
export const createEditDrafts = (storage: () => Storage | null) => createDrafts(EDIT, storage);

function createDrafts<Draft extends object>(shape: Shape<Draft>, storage: () => Storage | null) {
  let drafts: Map<string, Draft> | undefined;
  const listeners = new Set<() => void>();

  function all() {
    if (drafts) return drafts;
    drafts = new Map();
    try {
      const kept: unknown = JSON.parse(storage()?.getItem(shape.key) ?? "null");
      for (const [key, value] of Object.entries((kept as Record<string, Partial<Draft> | null> | null) ?? {})) {
        const draft = shape.read(value ?? {});
        if (draft) drafts.set(key, draft);
      }
    } catch {
      // Storage can be blocked or hold another version's value: drafts are then kept from now on.
    }
    return drafts;
  }

  return {
    get: (key: string): Draft => all().get(key) ?? shape.empty,
    set(key: string, change: Partial<Draft>) {
      const next = { ...(all().get(key) ?? shape.empty), ...change };
      if (shape.read(next)) all().set(key, next);
      else all().delete(key);
      try {
        storage()?.setItem(shape.key, JSON.stringify(Object.fromEntries(all())));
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

const local = () => (typeof window === "undefined" ? null : window.localStorage);
const reviews = { shared: createReviewDrafts(local), secret: createReviewDrafts(() => null) };
const issues = { shared: createIssueDrafts(local), secret: createIssueDrafts(() => null) };
const edits = { shared: createEditDrafts(local), secret: createEditDrafts(() => null) };

/** The session whose drafts are its own: a private one, or one the app does not know yet. */
export function usePrivateTo(session: string) {
  const client = useQueryClient();
  if (!session) return undefined;
  const known = client.getQueryData<SessionInfo[]>(["sessions"])?.find((row) => row.id === session);
  // The flag comes with the agent's start, the command before it.
  return known && !known.private && !known.command.includes("--no-session") ? undefined : session;
}

/**
 * The draft of `page`, the address of a pull request or an issue, and how to change it. Ordinary sessions share one for
 * each. A private session, named in `privateTo`, neither shows its draft to another session nor changes theirs.
 */
export function useReviewDraft(page: string, privateTo?: string) {
  const { drafts, key, draft, change } = useDraft(reviews, page, privateTo);
  return {
    draft,
    change,
    sent: (what: ReviewDraft, posted?: number) => drafts.set(key, withoutSent(drafts.get(key), what, posted)),
  };
}

/** The issue being written for `place`, a repository's folder or a tracker, kept in the same way. */
export function useIssueDraft(place: string, privateTo?: string) {
  const { drafts, key, draft, change } = useDraft(issues, place, privateTo);
  return { draft, change, clear: () => drafts.set(key, ISSUE.empty) };
}

/** The edit of `part` of `page`, such as its body or one comment, whose text on the host is `now`. */
export function useEditDraft(page: string, part: string, now: string, privateTo?: string) {
  const { draft, change } = useDraft(edits, `${page} ${part}`, privateTo);
  return {
    draft: draft.text,
    /** The host has another text than the one the edit began with. */
    stale: draft.text !== undefined && draft.from !== now,
    begin: () => change({ text: now, from: now }),
    change: (text: string) => change({ text }),
    close: () => change(EDIT.empty),
  };
}

type Drafts<Draft extends object> = ReturnType<typeof createDrafts<Draft>>;
function useDraft<Draft extends object>(
  { shared, secret }: { shared: Drafts<Draft>; secret: Drafts<Draft> },
  page: string,
  privateTo: string | undefined,
) {
  const [drafts, key] = privateTo === undefined ? [shared, page] : [secret, `${privateTo} ${page}`];
  const draft = useSyncExternalStore(
    drafts.subscribe,
    () => drafts.get(key),
    () => drafts.get(key),
  );
  return { drafts, key, draft, change: (change: Partial<Draft>) => drafts.set(key, change) };
}
