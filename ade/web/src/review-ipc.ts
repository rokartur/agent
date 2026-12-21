import { invoke } from "@tauri-apps/api/core";
import { reviewPrompt, sendPrompt, sessionAction, type SessionReply } from "./ipc";
import type {
  CheckoutInfo,
  CommitErrorKind,
  CommitMode,
  CommitOutcome,
  CommitSummary,
  HunkAction,
  ReviewMode,
  CommitError_Serialize as CommitError,
  CommitRequest_Serialize as CommitRequest,
  DiffScope_Serialize as DiffScope,
  FileStatusEntry_Serialize as FileStatusEntry,
  ReviewComment as ReviewCommentPayload,
  ReviewCommitResponse_Serialize as ReviewCommitResponse,
  ReviewSnapshot_Serialize as ReviewSnapshot,
  TurnSummary_Serialize as TurnSummary,
} from "./bindings";
export type {
  CheckoutInfo,
  CommitErrorKind,
  CommitMode,
  CommitOutcome,
  CommitSummary,
  HunkAction,
  ReviewMode,
  CommitError,
  CommitRequest,
  DiffScope,
  FileStatusEntry,
  ReviewCommentPayload,
  ReviewCommitResponse,
  ReviewSnapshot,
  TurnSummary,
};

export type EvalBuilderMode = "code-review" | "reviewer";

export type EvalBuilderRequest = {
  mode: EvalBuilderMode;
  command: string;
  args: string;
  sessionId: string;
  cwd: string;
  branch: string;
  reviewMode: ReviewMode;
  scope: DiffScope;
  baseRef: string;
  changedPaths: string[];
  commentCount: number;
};

/** Injectable IPC client so `DiffTab` can run against Tauri commands or isolated test doubles. */
export type ReviewClient = {
  snapshot: (
    id: string,
    scope: DiffScope,
    checkout: string | null,
    ignoreWhitespace: boolean,
  ) => Promise<ReviewSnapshot | null>;
  checkouts: (id: string) => Promise<CheckoutInfo[]>;
  stageFile: (id: string, checkout: string | null, path: string, staged: boolean) => Promise<void>;
  stageAll: (id: string, checkout: string | null, staged: boolean) => Promise<void>;
  discardFile: (id: string, checkout: string | null, path: string, untracked: boolean) => Promise<void>;
  applyHunk: (id: string, checkout: string | null, patch: string, action: HunkAction) => Promise<void>;
  commit: (id: string, checkout: string | null, request: CommitRequest) => Promise<ReviewCommitResponse>;
  formatCommentsPrompt: (comments: ReviewCommentPayload[]) => Promise<string>;
  sendPrompt: (id: string, prompt: string) => Promise<unknown>;
  runCommand?: (id: string, command: string) => Promise<SessionReply>;
};

export const tauriReviewClient: ReviewClient = {
  snapshot: (id, scope, checkout, ignoreWhitespace) =>
    invoke("review_snapshot", { id, scope, checkout, ignoreWhitespace }),
  checkouts: (id) => invoke("review_checkouts", { id }),
  stageFile: (id, checkout, path, staged) => invoke("review_stage_file", { id, checkout, path, staged }),
  stageAll: (id, checkout, staged) => invoke("review_stage_all", { id, checkout, staged }),
  discardFile: (id, checkout, path, untracked) => invoke("review_discard_file", { id, checkout, path, untracked }),
  applyHunk: (id, checkout, patch, action) => invoke("review_apply_hunk", { id, checkout, patch, action }),
  commit: (id, checkout, request) => invoke<ReviewCommitResponse>("review_commit", { id, checkout, request }),
  formatCommentsPrompt: (comments) => reviewPrompt(comments),
  sendPrompt: (id, prompt) => sendPrompt(id, prompt),
  runCommand: (id, command) => sessionAction(id, "command", command),
};
