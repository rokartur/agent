import type { ActivityEntry } from "./bindings";
import { msg } from "./internationalization";

export const KIND_LABELS = {
  needs_you: msg("Needs you"),
  finished: msg("Finished"),
  failed: msg("Failed"),
  new_worktree: msg("New worktree"),
};

const NEED_LABELS = {
  approval: msg("Needs approval"),
  question: msg("Needs input"),
  limit: msg("Usage limit reached"),
};

/** What an entry's thread does or waits for: the reason where the feed gives one, else the kind. */
export const entryLabel = ({ kind, needs }: Pick<ActivityEntry, "kind" | "needs">) =>
  needs ? NEED_LABELS[needs] : KIND_LABELS[kind];
