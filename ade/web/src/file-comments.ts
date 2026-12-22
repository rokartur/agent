import { Text } from "@codemirror/state";
import type { DiffComment } from "@rokartur/ui/diff-review";
import { parseMarkdown } from "@rokartur/ui/markdown";
import { maskFrontmatter } from "./file-preview-kind";

export type ReviewAnchor = Pick<DiffComment, "path" | "lines" | "excerpt">;

export function reviewAnchor(path: string, start: number, end: number, excerpt: string): ReviewAnchor {
  return { path, lines: { start, end }, excerpt };
}

/** The end of a CodeMirror selection is exclusive, including at the start of the next line. */
export function sourceReview(path: string, source: Text | string, anchor: number, head: number) {
  const doc = typeof source === "string" ? Text.of(source.split(/\r?\n/)) : source;
  const from = Math.min(anchor, head);
  const first = doc.lineAt(from);
  const last = doc.lineAt(Math.max(from, Math.max(anchor, head) - 1));
  return reviewAnchor(path, first.number, last.number, doc.sliceString(first.from, last.to));
}

/** The Markdown renderer keys each top-level block by its zero-based source line.
 * Wrapping the YAML header as a fenced block leaves those line numbers unchanged. */
export function markdownReviews(path: string, source: string) {
  const text = source.replaceAll("\r\n", "\n");
  const lines = text.split("\n");
  const { blocks } = parseMarkdown(maskFrontmatter(text));
  return blocks.map(({ key }, i) => {
    let end = blocks[i + 1]?.key ?? lines.length;
    while (end > key + 1 && (!lines[end - 1]?.trim() || /^ {0,3}\[\^[^\]]+\]:/.test(lines[end - 1]!))) end--;
    return reviewAnchor(path, key + 1, end, lines.slice(key, end).join("\n"));
  });
}

export function reviewLabel({ path, lines: { start, end } }: ReviewAnchor) {
  return path + ":" + start + (end === start ? "" : "-" + end);
}

export type ReviewMessage =
  | { kind: "read"; key: string }
  | { kind: "copy"; key: string; comments: DiffComment[] }
  | { kind: "change"; key: string; items: DiffComment[]; removed: DiffComment[] };

const empty: DiffComment[] = [];
const same = (a: DiffComment, b: DiffComment) =>
  a.id === b.id && a.text === b.text && a.path === b.path && a.side === b.side;

/** The main window keeps unsent comments while a tab is detached. Send changes by
 * comment id so a reply or a successful send cannot drop a concurrent addition. */
export class ReviewDrafts {
  private revision = 0;
  private changes = new Set<() => void>();
  version = () => this.revision;
  subscribeAll = (listener: () => void) => {
    this.changes.add(listener);
    return () => {
      this.changes.delete(listener);
    };
  };
  forSession(session: string) {
    const prefix = "[" + JSON.stringify(session) + ",";
    return [...this.entries].filter(([key]) => key.startsWith(prefix));
  }
  private entries = new Map<string, DiffComment[]>();
  private listeners = new Map<string, Set<() => void>>();
  private post: (message: ReviewMessage) => void;
  constructor(post: (message: ReviewMessage) => void = () => {}) {
    this.post = post;
  }
  read(key: string) {
    return this.entries.get(key) ?? empty;
  }
  subscribe(key: string, listener: () => void) {
    const group = this.listeners.get(key) ?? new Set();
    group.add(listener);
    this.listeners.set(key, group);
    if (group.size === 1 && !this.entries.has(key)) this.post({ kind: "read", key });
    return () => {
      group.delete(listener);
      if (!group.size) this.listeners.delete(key);
    };
  }
  add(key: string, at: ReviewAnchor, text: string) {
    const comment: DiffComment = {
      ...at,
      id: crypto.randomUUID(),
      side: "new",
      startSide: "new",
      createdAt: Date.now(),
      author: { name: "You" },
      text: text.trim(),
    };
    this.replace(key, [], [comment]);
    return comment;
  }
  remove(key: string, comments: DiffComment[]) {
    this.replace(key, comments, []);
  }
  replace(key: string, previous: DiffComment[], next: DiffComment[]) {
    const old = new Map(previous.map((c) => [c.id, c]));
    const retained = new Set(next.map((c) => c.id));
    const items = next.filter((item) => old.get(item.id) !== item);
    const removed = previous.filter((item) => !retained.has(item.id));
    if (!items.length && !removed.length) return;
    const message = { kind: "change", key, items, removed } as const;
    this.receive(message);
    this.post(message);
  }
  receive(message: ReviewMessage) {
    const { key } = message;
    const current = this.read(key);
    if (message.kind === "read") {
      if (current.length) this.post({ kind: "copy", key, comments: current });
      return;
    }
    let next: DiffComment[];
    if (message.kind === "copy") {
      if (current.length || !this.listeners.has(key)) return;
      next = message.comments;
    } else {
      const changed = new Map(current.map((item) => [item.id, item]));
      for (const comment of message.removed) {
        const saved = changed.get(comment.id);
        if (saved && same(saved, comment)) changed.delete(comment.id);
      }
      for (const comment of message.items) changed.set(comment.id, comment);
      next = [...changed.values()];
    }
    if (next.length) this.entries.set(key, next);
    else this.entries.delete(key);
    this.revision++;
    for (const listener of this.changes) listener();
    for (const listener of this.listeners.get(key) ?? []) listener();
  }
}
