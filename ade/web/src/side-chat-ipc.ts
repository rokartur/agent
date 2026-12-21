// The commands of `ade/tauri/src/branches.rs`: forks and side chats. Tauri turns a Rust parameter `side_chat` into
// the argument `sideChat`, so the arguments below are camelCase.
import { invoke } from "@tauri-apps/api/core";
import type {
  Branch,
  BranchOptions,
  ForkArguments,
  ForkPlan,
  Inherited,
  Mention,
  Relations,
} from "./side-chat-bindings";

export type { ForkArguments };

/** What session `id` can branch into. `started` says whether the page shows a prompt in it. */
export const branchOptions = (id: string, started: boolean) => invoke<BranchOptions>("branch_options", { id, started });

/** Where a fork of session `id` would work, and the setup script to show before it is made. Writes nothing. */
export const branchForkPlan = (id: string) => invoke<ForkPlan>("branch_fork_plan", { id });

/** Forks a session at a reply, in a worktree of its own. Open the session the answer names, not `request.id`. */
export const branchFork = (request: ForkArguments) => invoke<Branch>("branch_fork", { request });

/** Opens a side chat of `source` as session `id`, with `quote` as its draft, unsent. */
export const branchSideChat = (source: string, id: string, quote: string | null) =>
  invoke<Branch>("branch_side_chat", { source, id, quote });

/** Starts side chat `id`'s agent on its source's model, effort and mode. */
export const branchInherit = (id: string) => invoke<Inherited>("branch_inherit", { id });

/** The session `id` was made from, and the side chats and forks made from it. */
export const branchRelations = (id: string) => invoke<Relations>("branch_relations", { id });

/** The tab of side chat `id` closed. True when nobody had written in it and it was deleted. */
export const branchClose = (id: string) => invoke<boolean>("branch_close", { id });

/** Deletes side chat `id` for good. */
export const branchDelete = (id: string) => invoke<void>("branch_delete", { id });

/** "Add to chat": how the next message of side chat `id`'s source names it. */
export const branchMention = (id: string) => invoke<Mention>("branch_mention", { id });
