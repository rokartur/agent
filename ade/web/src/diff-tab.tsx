import { DiffVoice } from "./review-voice";
import { canCompare, ReviewImage, type Comparison } from "./review-image";
import { devicePreferences, useDevicePreferences } from "./settings-store";
import { Button } from "@rokartur/ui/button";
import {
  DiffReviewBody,
  DiffReviewCounts,
  DiffReviewEmpty,
  DiffReviewEmptyDescription,
  DiffReviewEmptyTitle,
  DiffReviewFile,
  DiffReviewFiles,
  DiffReviewFileTree,
  DiffReviewRoot,
  DiffReviewSidebar,
  DiffReviewTitle,
  DiffReviewToolbar,
  DiffReviewViewOptions,
  DiffReviewViewToggle,
  useDiffReviewSurface,
  type ReviewFile,
} from "@rokartur/ui/diff-review";
import { DropdownMenuItem, DropdownMenuPanel, DropdownMenuRoot, DropdownMenuTrigger } from "@rokartur/ui/dropdown-menu";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { coalesceRefresh, reviewPath, type DiffRequest } from "./diff-request";
import { DiffPreview } from "./recorded-diff";
import { useDiffDecoration } from "./diff-decoration";
import { DiffFindBar } from "./diff-find";
import { useReviewQueue } from "./file-review";
import { findReviewLine, LargeDiffFiles } from "./diff-large";
import { needsVirtualDiff, type DiffBlock } from "./diff-large-model";
import { Icon } from "./icon";
import { ReviewFinish } from "./review-finish";
import type { SessionInfo } from "./ipc";
import { onRecords } from "./live";
import { ReviewCommitBar } from "./review-commit-bar";
import { ReviewCheckout, ReviewFileActionsStrip, ReviewGitSidebar } from "./review-git-panel";
import {
  tauriReviewClient,
  type CommitRequest,
  type DiffScope,
  type EvalBuilderMode,
  type EvalBuilderRequest,
  type FileStatusEntry,
  type HunkAction,
  type ReviewClient,
  type ReviewMode,
  type ReviewSnapshot,
} from "./review-ipc";
import {
  buildEvalBuilderRequest,
  defaultScopeForMode,
  findDiffMatches,
  isTestFile,
  parseGitPatch,
  parseGitPatchWithHunks,
  relocateComments,
  scopeKey,
  summarizeFiles,
  type DiffSearchMatch,
  type ParsedGitFile,
} from "./review-model";

export type DiffTabProps = {
  request?: DiffRequest;
  onWorktreeRemoved?: (repo: string) => void;
  onTaken?: (request: DiffRequest) => void;
  session: SessionInfo;
  /** Initial view mode: `"changes"` (`/changes`, turn/session edits) or `"git"` (`/git`, repo & worktrees). */
  initialMode?: ReviewMode;
  initialScope?: DiffScope;
  /** Integration callback for `/eval-builder` and `/eval-builder reviewer` invoked from the review toolbar. */
  onEvalBuilder?: (request: EvalBuilderRequest) => void;
  /** Optional override for sending review comment prompts to the session. */
  onSendPrompt?: (prompt: string) => Promise<void>;
  /** Injectable IPC client (defaults to Tauri commands). */
  client?: ReviewClient;
};

/**
 * Unified `/changes` and `/git` diff review surface built on `@rokartur/ui/diff-review` and TanStack Query/Hotkeys.
 */
export function DiffTab({
  request,
  onTaken,
  onWorktreeRemoved,
  session,
  initialMode = request ? "changes" : "git",
  initialScope = request ? { kind: "session" } : undefined,
  onEvalBuilder,
  onSendPrompt,
  client = tauriReviewClient,
}: DiffTabProps) {
  const containerRef = useRef<HTMLDivElement>(null);
  const findToggleRef = useRef<HTMLButtonElement>(null);
  const queryClient = useQueryClient();

  const [opening, setOpening] = useState(request);
  const [mode, setMode] = useState<ReviewMode>(initialMode);
  const [scope, setScope] = useState<DiffScope>(initialScope ?? defaultScopeForMode(initialMode));
  const [checkout, setCheckout] = useState<string | null>(null);
  const { diffLayout, diffColorScheme, diffIgnoreWhitespace: ignoreWhitespace } = useDevicePreferences();
  const [hideTests, setHideTests] = useState(false);
  const [markWhitespace, setMarkWhitespace] = useState(false);
  const [finding, setFinding] = useState(false);
  const [findQuery, setFindQuery] = useState("");
  const [findIndex, setFindIndex] = useState(0);
  const [actionError, setActionError] = useState<string | null>(null);

  const activeScopeKey = scopeKey(mode, scope, checkout);

  const checkoutsQuery = useQuery({
    queryKey: ["review-checkouts", session.id, session.cwd, session.remote_cwd],
    queryFn: () => client.checkouts(session.id),
  });

  const snapshotQuery = useQuery({
    queryKey: ["review-snapshot", session.id, session.cwd, session.remote_cwd, scope, checkout, ignoreWhitespace],
    queryFn: () => client.snapshot(session.id, scope, checkout, ignoreWhitespace),
  });

  const lastRequest = useRef<DiffRequest | undefined>(undefined);
  useLayoutEffect(() => {
    if (!request || request === lastRequest.current || request.owner !== session.id) return;
    lastRequest.current = request;
    setOpening(request);
    setMode("changes");
    setScope({ kind: "session" });
    setCheckout(null);
    setHideTests(false);
    setFinding(false);
    setActionError(null);
    if (mode === "changes" && scope.kind === "session" && checkout === null) {
      // The pane is already on this query, so switching tabs won't fetch it.
      void snapshotQuery.refetch({ cancelRefetch: false });
    }
    onTaken?.(request);
  }, [request, onTaken, session.id, mode, scope, checkout, snapshotQuery.refetch]);

  const refresh = useRef<ReturnType<typeof coalesceRefresh> | null>(null);
  const waiting = useRef(false);
  useEffect(() => {
    const key = ["review-snapshot", session.id];
    let closed = false;
    const queue = coalesceRefresh(async () => {
      // TanStack reuses the initial fetch promise. Wait for it before
      // invalidating, or a turn ending during the first read would be lost.
      const reads = queryClient.getQueryCache().findAll({ queryKey: key, fetchStatus: "fetching" });
      if (reads.length) await Promise.allSettled(reads.map((query) => query.promise));
      if (closed) return;
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: key }),
        queryClient.invalidateQueries({ queryKey: ["review-checkouts", session.id] }),
      ]);
    });
    refresh.current = queue;
    const off = onRecords(session.id, (batch) => {
      if (
        batch.some(
          ({ event }) =>
            event.type === "turn_end" ||
            (waiting.current &&
              (event.type === "tool_update" || event.type === "tool_call") &&
              (event.status === "completed" || event.content?.length)),
        )
      )
        queue.request();
    });
    return () => {
      closed = true;
      queue.dispose();
      refresh.current = null;
      off();
    };
  }, [session.id, queryClient]);

  const refreshAll = () => {
    setActionError(null);
    refresh.current?.request();
    void queryClient.invalidateQueries({ queryKey: ["sessions"] });
  };

  useHotkey(
    "Mod+F",
    (event) => {
      event.preventDefault();
      setFinding(true);
    },
    { target: containerRef },
  );

  useHotkey(
    "Mod+Shift+R",
    (event) => {
      event.preventDefault();
      refreshAll();
    },
    { target: containerRef },
  );

  const invalidateAfterGitMutation = async () => {
    setActionError(null);
    await Promise.all([
      queryClient.invalidateQueries({ queryKey: ["review-snapshot", session.id] }),
      queryClient.invalidateQueries({ queryKey: ["review-checkouts", session.id] }),
    ]);
  };

  const stageFileMutation = useMutation({
    mutationFn: ({ path, staged }: { path: string; staged: boolean }) =>
      client.stageFile(session.id, checkout, path, staged),
    onSuccess: invalidateAfterGitMutation,
    onError: (error: unknown) => setActionError(String(error)),
  });

  const stageAllMutation = useMutation({
    mutationFn: (staged: boolean) => client.stageAll(session.id, checkout, staged),
    onSuccess: invalidateAfterGitMutation,
    onError: (error: unknown) => setActionError(String(error)),
  });

  const discardFileMutation = useMutation({
    mutationFn: ({ path, untracked }: { path: string; untracked: boolean }) =>
      client.discardFile(session.id, checkout, path, untracked),
    onSuccess: invalidateAfterGitMutation,
    onError: (error: unknown) => setActionError(String(error)),
  });

  const applyHunkMutation = useMutation({
    mutationFn: ({ patch, action }: { patch: string; action: HunkAction }) =>
      client.applyHunk(session.id, checkout, patch, action),
    onSuccess: invalidateAfterGitMutation,
    onError: (error: unknown) => setActionError(String(error)),
  });

  const mutating =
    stageFileMutation.isPending ||
    stageAllMutation.isPending ||
    discardFileMutation.isPending ||
    applyHunkMutation.isPending;

  const snapshot = snapshotQuery.data;
  const allDiffFiles = useMemo(() => parseGitPatch(snapshot?.patch ?? ""), [snapshot?.patch]);
  const parsedHunkFiles = useMemo(() => {
    const map = new Map<string, ParsedGitFile>();
    for (const file of parseGitPatchWithHunks(snapshot?.patch ?? "")) {
      map.set(file.path, file);
    }
    return map;
  }, [snapshot?.patch]);

  const visibleFiles = useMemo(
    () => (hideTests ? allDiffFiles.filter((file) => !isTestFile(file.path)) : allDiffFiles),
    [allDiffFiles, hideTests],
  );
  const hiddenTestCount = allDiffFiles.length - visibleFiles.length;
  const targetPath = useMemo(() => {
    if (!opening || !snapshot || mode !== "changes" || scope.kind !== "session" || checkout !== null) return;
    return reviewPath(
      opening.path,
      session.remote_cwd ?? session.cwd,
      snapshot.checkout_path || snapshot.repo_root,
      visibleFiles.map((file) => file.path),
    );
  }, [opening, session.cwd, session.remote_cwd, scope.kind, mode, checkout, snapshot, visibleFiles]);
  waiting.current = !!opening && !targetPath;
  const recorded = opening && !targetPath && (
    <section
      aria-label="Recorded change"
      className="max-h-64 shrink-0 overflow-auto border-b border-border p-2 text-xs"
    >
      <div className="mb-1 flex items-center justify-between gap-2">
        <p role="status">Showing the change recorded in this conversation. The file isn’t in the current diff.</p>
        <Button size="sm" variant="ghost" onClick={() => setOpening(undefined)}>
          Dismiss
        </Button>
      </div>
      <DiffPreview diff={opening.change} />
    </section>
  );

  const review = useReviewQueue(session.id, activeScopeKey, client, onSendPrompt);
  const { comments: rawComments, replace: setComments, sendError } = review;
  const comments = useMemo(() => relocateComments(rawComments, allDiffFiles), [rawComments, allDiffFiles]);

  const searchMatches = useMemo(
    () => (finding ? findDiffMatches(visibleFiles, findQuery) : []),
    [finding, visibleFiles, findQuery],
  );
  const activeSearchMatch = searchMatches.length > 0 ? searchMatches[findIndex % searchMatches.length] : null;

  const handleModeSwitch = (nextMode: ReviewMode) => {
    if (nextMode === mode) return;
    setOpening(undefined);
    setMode(nextMode);
    setActionError(null);
    if (nextMode === "changes") {
      setCheckout(null);
      setScope({ kind: "turn", turn_index: null });
    } else {
      setScope({ kind: "uncommitted" });
    }
  };

  const handleSendComments = () => review.send(comments);

  const command = useMutation({
    retry: false,
    mutationFn: async (text: string) => {
      if (onSendPrompt) return onSendPrompt(text);
      if (session.command[1] !== "serve") {
        await client.sendPrompt(session.id, text);
        return;
      }
      // The attached CLI expands its own templates and keeps the command in
      // history. A regular prompt cannot run a slash command on this transport.
      if (!client.runCommand) throw new Error("Session commands are unavailable.");
      const reply = await client.runCommand(session.id, text);
      if (!reply.started) throw new Error(reply.text || "The session did not start a review.");
    },
    onError: (error, text) =>
      setActionError(`Could not run ${text}: ${error instanceof Error ? error.message : String(error)}`),
  });

  const handleEvalBuilder = (evalMode: EvalBuilderMode) => {
    if (!snapshot || command.isPending) return;
    setActionError(null);
    const request = buildEvalBuilderRequest({
      mode: evalMode,
      sessionId: session.id,
      cwd: session.cwd,
      snapshot,
      changedPaths: visibleFiles.map((file) => file.path),
      commentCount: comments.length,
    });
    if (onEvalBuilder) {
      onEvalBuilder(request);
      return;
    }
    command.mutate(request.command);
  };

  const handleCommit = async (request: CommitRequest) => {
    const response = await client.commit(session.id, checkout, request);
    if (response.status === "committed") {
      await invalidateAfterGitMutation();
    }
    return response;
  };

  if (snapshotQuery.isError) {
    return (
      <div role="alert" className="flex flex-col gap-3 p-4 text-sm">
        <p className="font-medium text-danger">{String(snapshotQuery.error)}</p>
        {recorded}
        <p className="text-xs text-secondary">
          Your draft review comments were preserved. Reset the comparison base or refresh to recover.
        </p>
        <div className="flex flex-wrap items-center gap-2">
          {scope.kind === "branch" && scope.against && (
            <Button size="sm" onClick={() => setScope({ kind: "branch", against: null })}>
              Compare with start commit
            </Button>
          )}
          {scope.kind === "commit" && (
            <Button size="sm" onClick={() => setScope({ kind: "uncommitted" })}>
              Back to uncommitted changes
            </Button>
          )}
          <Button variant="ghost" size="sm" onClick={refreshAll}>
            Retry
          </Button>
        </div>
      </div>
    );
  }

  if (snapshot === null) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 p-6 text-center text-sm">
        <Icon name="git-branch" className="mb-1 size-6 text-muted" />
        <p className="font-medium">No repository</p>
        {recorded}
        <p className="max-w-52 text-xs leading-5 text-secondary">Open a Git project to review changes here.</p>
      </div>
    );
  }

  if (!snapshot) return null;

  const fileStatusByPath = new Map<string, FileStatusEntry>(snapshot.files.map((file) => [file.path, file]));
  const counts = summarizeFiles(snapshot.files);
  const checkouts = checkoutsQuery.data ?? [];
  const served = session.command[1] === "serve";
  const hostOption = session.command.indexOf("--on");
  const remote = served && hostOption >= 0 && session.command[hostOption + 1] !== "local";
  const current = checkout === null || checkouts.some((entry) => entry.path === checkout && entry.is_current);
  const wrongCheckout = served && (remote || !current);
  const showCommitBar =
    mode === "git" &&
    (scope.kind === "unstaged" || scope.kind === "staged" || scope.kind === "uncommitted" || scope.kind === "branch");

  return (
    <div
      ref={containerRef}
      data-diff-review
      data-diff-colors={diffColorScheme}
      tabIndex={-1}
      className="flex h-full flex-col outline-none"
      data-testid="review-root"
    >
      <DiffVoice container={containerRef} />
      {/* Mode bar: preserves explicit /changes vs /git distinction, scope controls, base ref, and /eval-builder */}
      <div className="flex flex-none flex-wrap items-center gap-2 border-b border-border bg-surface/50 px-3 py-1.5 text-xs">
        <div
          role="tablist"
          aria-label="Review mode"
          className="inline-flex rounded border border-border bg-background p-0.5"
        >
          <button
            type="button"
            role="tab"
            aria-selected={mode === "changes"}
            onClick={() => handleModeSwitch("changes")}
            className={`rounded px-2 py-0.5 font-medium transition-colors ${
              mode === "changes" ? "bg-surface-muted text-foreground" : "text-secondary hover:text-foreground"
            }`}
          >
            /changes
          </button>
          <button
            type="button"
            role="tab"
            aria-selected={mode === "git"}
            onClick={() => handleModeSwitch("git")}
            className={`rounded px-2 py-0.5 font-medium transition-colors ${
              mode === "git" ? "bg-surface-muted text-foreground" : "text-secondary hover:text-foreground"
            }`}
          >
            /git
          </button>
        </div>

        <ScopeControls
          mode={mode}
          scope={scope}
          snapshot={snapshot}
          counts={counts}
          onChangeScope={(next) => {
            setOpening(undefined);
            setScope(next);
          }}
        />

        {mode === "git" &&
          current &&
          !remote &&
          !session.remote_cwd &&
          session.branch &&
          session.project &&
          session.project !== session.cwd &&
          onWorktreeRemoved && <ReviewFinish id={session.id} busy={mutating} onRemoved={onWorktreeRemoved} />}
        {mode === "git" && (
          <ReviewCheckout
            checkouts={checkouts}
            selectedCheckout={checkout}
            onSelectCheckout={(next) => {
              setOpening(undefined);
              setCheckout(next);
              setActionError(null);
            }}
          />
        )}
        <span className="flex min-w-0 max-w-full flex-wrap items-center gap-1 text-secondary">
          <span aria-hidden="true">→</span>
          {snapshot.detached ? (
            <span className="rounded bg-surface-muted px-1.5 py-0.5 font-medium text-warning">detached HEAD</span>
          ) : (
            <span className="truncate font-mono text-foreground" title={snapshot.branch || "HEAD"}>
              {snapshot.branch || "HEAD"}
            </span>
          )}
          {snapshot.start_from && (
            <span className="truncate text-secondary" title={snapshot.start_from}>
              from {snapshot.start_from}
            </span>
          )}
          {snapshot.conflicts.length > 0 && (
            <span className="rounded bg-danger/15 px-1.5 py-0.5 font-medium text-danger">
              {snapshot.conflicts.length} conflicted
            </span>
          )}
          {snapshot.truncated && <span>· cut at 3 MiB</span>}
          {snapshot.omitted > 0 && <span>· {snapshot.omitted} untracked omitted</span>}
        </span>

        <span className="flex-1" />

        {served && !remote && scope.kind === "uncommitted" && (
          <Button
            variant="secondary"
            size="sm"
            title={
              current ? "Run /code-review on uncommitted changes" : "Select this session’s checkout to start a review"
            }
            disabled={command.isPending || !current || snapshot.files.length === 0}
            onClick={() => {
              setActionError(null);
              command.mutate("/code-review");
            }}
          >
            Review changes
          </Button>
        )}
        <DropdownMenuRoot>
          <DropdownMenuTrigger
            disabled={command.isPending || (wrongCheckout && !onEvalBuilder)}
            label="Eval Builder"
            icon={<Icon name="wand-sparkles" className="size-3.5" />}
          />
          <DropdownMenuPanel>
            <DropdownMenuItem
              item={{
                label: "Run /eval-builder (code review)",
                onSelect: () => void handleEvalBuilder("code-review"),
              }}
            />
            <DropdownMenuItem
              item={{
                label: "Run /eval-builder reviewer (auto-mode)",
                onSelect: () => void handleEvalBuilder("reviewer"),
              }}
            />
          </DropdownMenuPanel>
        </DropdownMenuRoot>
      </div>

      {actionError && (
        <div
          role="alert"
          data-testid="review-action-error"
          className="flex flex-none items-center gap-2 border-b border-danger/30 bg-danger/10 px-3 py-1.5 text-xs text-danger"
        >
          <Icon name="circle-alert" className="size-3.5 shrink-0" />
          <span className="min-w-0 flex-1 whitespace-pre-wrap">{actionError}</span>
          <Button variant="ghost" size="sm" onClick={refreshAll}>
            Refresh
          </Button>
          <Button variant="ghost" size="sm" onClick={() => setActionError(null)}>
            Dismiss
          </Button>
        </div>
      )}

      {recorded}
      <DiffReviewRoot
        files={visibleFiles}
        view={diffLayout === "split" ? "split" : "unified"}
        onViewChange={(view) => devicePreferences.set({ diffLayout: view === "split" ? "split" : "stacked" })}
        largeDiffLines={Number.MAX_SAFE_INTEGER}
        readOnly
        comments={comments}
        onCommentsChange={setComments}
        author={{ name: "You" }}
        className="min-h-0 flex-1"
      >
        <DiffReviewToolbar className="h-auto min-h-11 flex-wrap gap-x-1 gap-y-1 py-1.5">
          <DiffReviewTitle>{mode === "changes" ? "Session changes" : "Git diff"}</DiffReviewTitle>
          <DiffReviewCounts />
          <span className="flex-1" />
          <div className="flex flex-wrap items-center gap-1 @max-2xl/diff-review:order-last @max-2xl/diff-review:w-full">
            <Button
              variant="ghost"
              size="sm"
              aria-pressed={ignoreWhitespace}
              aria-label="Ignore whitespace on server"
              onClick={() => devicePreferences.set({ diffIgnoreWhitespace: !ignoreWhitespace })}
            >
              {ignoreWhitespace ? "Whitespace ignored" : "Ignore whitespace"}
            </Button>
            <Button
              variant="ghost"
              size="sm"
              aria-pressed={hideTests}
              aria-label="Hide test files"
              onClick={() => setHideTests((value) => !value)}
            >
              {hideTests && hiddenTestCount > 0 ? `Tests hidden (${hiddenTestCount})` : "Hide tests"}
            </Button>
          </div>
          <div className="ms-auto flex items-center gap-1">
            <Button
              variant="ghost"
              size="sm"
              aria-pressed={markWhitespace}
              aria-label="Mark tabs and trailing whitespace"
              onClick={() => setMarkWhitespace((value) => !value)}
            >
              ¶
            </Button>
            <Button
              ref={findToggleRef}
              variant="ghost"
              size="sm"
              aria-label="Find in diff"
              aria-pressed={finding}
              onClick={() => {
                setFindIndex(0);
                setFinding((open) => !open);
              }}
            >
              <Icon name="search" className="size-3.5" />
            </Button>
            <Button
              variant="ghost"
              size="sm"
              aria-label="Refresh diff"
              disabled={snapshotQuery.isFetching}
              onClick={refreshAll}
            >
              <Icon name="refresh-cw" className="size-3.5" />
            </Button>
            <DiffReviewViewToggle />
            <DiffReviewViewOptions />
          </div>
        </DiffReviewToolbar>

        {finding && (
          <DiffFindBar
            query={findQuery}
            onQueryChange={(next) => {
              setFindQuery(next);
              setFindIndex(0);
            }}
            matches={searchMatches}
            activeIndex={findIndex}
            onStep={(delta) =>
              setFindIndex((current) =>
                searchMatches.length === 0 ? 0 : (current + delta + searchMatches.length) % searchMatches.length,
              )
            }
            onClose={() => {
              setFinding(false);
              setFindIndex(0);
              findToggleRef.current?.focus();
            }}
          />
        )}

        <DiffReviewBodyWithControls
          needle={finding ? findQuery.trim() : ""}
          markWhitespace={markWhitespace}
          target={targetPath}
          onRevealed={() => setOpening(undefined)}
          mode={mode}
          hideTests={hideTests}
          comparison={{ id: session.id, scope, checkout, revision: snapshotQuery.dataUpdatedAt }}
          scope={scope}
          snapshot={snapshot}
          fileStatusByPath={fileStatusByPath}
          parsedHunkFiles={parsedHunkFiles}
          activeSearchMatch={activeSearchMatch ?? null}
          busy={mutating}
          onStageFile={(path, staged) => stageFileMutation.mutate({ path, staged })}
          onStageAll={(staged) => stageAllMutation.mutate(staged)}
          onDiscardFile={(path, untracked) => discardFileMutation.mutate({ path, untracked })}
          onApplyHunk={(patch, action) => applyHunkMutation.mutate({ patch, action })}
        />
      </DiffReviewRoot>

      {comments.length > 0 && (
        <div
          data-testid="review-comments-bar"
          className="flex flex-none flex-wrap items-center gap-2 border-t border-border-subtle bg-surface px-3 py-2 text-xs"
        >
          <span className={`min-w-0 flex-1 ${sendError ? "text-danger" : "text-secondary"}`}>
            {sendError
              ? `Could not send comments (${sendError}). Your draft comments were preserved.`
              : "The agent receives every comment in one prompt."}
          </span>
          <Button variant="ghost" size="sm" onClick={() => setComments([])}>
            Clear
          </Button>
          <Button size="sm" disabled={review.busy} onClick={() => void handleSendComments()}>
            {sendError ? "Retry send" : comments.length === 1 ? "Send 1 comment" : `Send ${comments.length} comments`}
          </Button>
        </div>
      )}

      {showCommitBar && (
        <ReviewCommitBar snapshot={snapshot} busy={mutating} onCommit={handleCommit} onRefresh={refreshAll} />
      )}
    </div>
  );
}

function ScopeControls({
  mode,
  scope,
  snapshot,
  counts,
  onChangeScope,
}: {
  mode: ReviewMode;
  scope: DiffScope;
  snapshot: ReviewSnapshot;
  counts: ReturnType<typeof summarizeFiles>;
  onChangeScope: (next: DiffScope) => void;
}) {
  if (mode === "changes") {
    return (
      <div className="flex min-w-0 max-w-full flex-wrap items-center gap-1.5 [&_select]:min-w-0">
        <select
          aria-label="Changes scope"
          value={scope.kind}
          onChange={(event) => {
            const kind = event.target.value;
            if (kind === "turn") onChangeScope({ kind: "turn", turn_index: null });
            else if (kind === "session") onChangeScope({ kind: "session" });
            else onChangeScope({ kind: "branch", against: null });
          }}
          className="rounded border border-border bg-background px-2 py-0.5 text-xs text-foreground"
        >
          <option value="turn">Turn changes</option>
          <option value="session">Session changes</option>
          <option value="branch">Branch vs base</option>
        </select>

        {scope.kind === "turn" && snapshot.turns.length > 0 && (
          <select
            aria-label="Turn selector"
            value={scope.turn_index === null ? "" : String(scope.turn_index)}
            onChange={(event) =>
              onChangeScope({
                kind: "turn",
                turn_index: event.target.value === "" ? null : Number(event.target.value),
              })
            }
            className="max-w-56 rounded border border-border bg-background px-2 py-0.5 text-xs text-foreground"
          >
            <option value="">Latest turn</option>
            {snapshot.turns.map((turn) => (
              <option key={turn.index} value={String(turn.index)}>
                Turn {turn.index + 1}
                {turn.prompt ? ` · ${turn.prompt}` : ""} ({turn.files.length})
              </option>
            ))}
          </select>
        )}

        {scope.kind === "branch" && (
          <select
            aria-label="Diff base"
            value={scope.against ?? ""}
            onChange={(event) => onChangeScope({ kind: "branch", against: event.target.value || null })}
            className="rounded border border-border bg-background px-2 py-0.5 text-xs text-foreground"
          >
            <option value="">Start commit</option>
            {snapshot.refs.map((reference) => (
              <option key={reference} value={reference}>
                {reference}
              </option>
            ))}
          </select>
        )}
      </div>
    );
  }

  return (
    <div className="flex min-w-0 max-w-full flex-wrap items-center gap-1.5 [&_select]:min-w-0">
      <select
        aria-label="Git scope"
        value={scope.kind}
        onChange={(event) => {
          const kind = event.target.value;
          if (kind === "unstaged") onChangeScope({ kind: "unstaged" });
          else if (kind === "staged") onChangeScope({ kind: "staged" });
          else if (kind === "uncommitted") onChangeScope({ kind: "uncommitted" });
          else if (kind === "branch") onChangeScope({ kind: "branch", against: null });
          else if (kind === "commit" && snapshot.commits.length > 0) {
            onChangeScope({ kind: "commit", sha: snapshot.commits[0]!.sha });
          }
        }}
        className="rounded border border-border bg-background px-2 py-0.5 text-xs text-foreground"
      >
        <option value="uncommitted">Uncommitted ({counts.total})</option>
        <option value="unstaged">Unstaged ({counts.unstaged + counts.untracked})</option>
        <option value="staged">Staged ({counts.staged})</option>
        <option value="branch">Branch vs base</option>
        <option value="commit" disabled={snapshot.commits.length === 0}>
          Commits ({snapshot.commits.length})
        </option>
      </select>

      {scope.kind === "branch" && (
        <select
          aria-label="Diff base"
          value={scope.against ?? ""}
          onChange={(event) => onChangeScope({ kind: "branch", against: event.target.value || null })}
          className="rounded border border-border bg-background px-2 py-0.5 text-xs text-foreground"
        >
          <option value="">Start commit</option>
          {snapshot.refs.map((reference) => (
            <option key={reference} value={reference}>
              {reference}
            </option>
          ))}
        </select>
      )}

      {scope.kind === "commit" && snapshot.commits.length > 0 && (
        <select
          aria-label="Commit selector"
          value={scope.sha}
          onChange={(event) => onChangeScope({ kind: "commit", sha: event.target.value })}
          className="max-w-64 rounded border border-border bg-background px-2 py-0.5 text-xs text-foreground"
        >
          {snapshot.commits.map((commit) => (
            <option key={commit.sha} value={commit.sha}>
              {commit.short_sha} · {commit.subject}
            </option>
          ))}
        </select>
      )}
    </div>
  );
}

function DiffReviewBodyWithControls({
  needle,
  markWhitespace,
  hideTests,
  comparison,
  target,
  onRevealed,
  mode,
  scope,
  snapshot,
  fileStatusByPath,
  parsedHunkFiles,
  activeSearchMatch,
  busy,
  onStageFile,
  onStageAll,
  onDiscardFile,
  onApplyHunk,
}: {
  needle: string;
  markWhitespace: boolean;
  hideTests: boolean;
  comparison: Comparison;
  target?: string;
  onRevealed: () => void;
  mode: ReviewMode;
  scope: DiffScope;
  snapshot: ReviewSnapshot;
  fileStatusByPath: Map<string, FileStatusEntry>;
  parsedHunkFiles: Map<string, ParsedGitFile>;
  activeSearchMatch: DiffSearchMatch | null;
  busy: boolean;
  onStageFile: (path: string, staged: boolean) => void;
  onStageAll: (staged: boolean) => void;
  onDiscardFile: (path: string, untracked: boolean) => void;
  onApplyHunk: (patch: string, action: HunkAction) => void;
}) {
  const { state, actions } = useDiffReviewSurface();
  const [selected, setSelected] = useState<{ path: string } | null>(null);
  const { diffFilesCollapsed } = useDevicePreferences();
  const virtual =
    state.review.files.length > 0 &&
    (diffFilesCollapsed || needsVirtualDiff(state.review.files) || state.review.files.some(canCompare));
  const { listRef, layout } = state;
  useDiffDecoration(listRef, needle, markWhitespace, activeSearchMatch, snapshot.agent_lines, virtual);
  useLayoutEffect(() => {
    if (!target) return;
    const file = state.review.files.find((entry) => entry.path === target);
    if (!file) return;
    if (virtual) setSelected({ path: target });
    else {
      const row = listRef.current?.querySelector<HTMLElement>('[data-file-id="' + CSS.escape(file.id) + '"]');
      if (!row) return;
      row
        .querySelector<HTMLButtonElement>(
          '[data-slot=diff-review-file-header] button[aria-controls][aria-expanded="false"]',
        )
        ?.click();
    }
    actions.selectFile(file.id);
    onRevealed();
  }, [target, onRevealed, actions, state.review.files, virtual, listRef]);
  useLayoutEffect(() => {
    if (virtual || !activeSearchMatch) return;
    const file = listRef.current?.querySelector<HTMLElement>(
      `[data-file-id="${CSS.escape(activeSearchMatch.filePath)}"]`,
    );
    if (!file) return;
    file
      .querySelector<HTMLButtonElement>(
        '[data-slot=diff-review-file-header] button[aria-controls][aria-expanded="false"]',
      )
      ?.click();
    // React must first commit the disclosure change for a folded file.
    let line: HTMLElement | undefined;
    const frame = requestAnimationFrame(() => {
      line = findReviewLine(file, activeSearchMatch);
      if (!line) return;
      line.setAttribute("data-search-hit", "");
      line.scrollIntoView({ block: "center", inline: "nearest", behavior: "instant" });
    });
    return () => {
      cancelAnimationFrame(frame);
      line?.removeAttribute("data-search-hit");
    };
  }, [activeSearchMatch, virtual, listRef, layout]);

  const controls = (file: ReviewFile, block?: DiffBlock, onToggle?: () => void) => (
    <>
      <ReviewFileActionsStrip
        path={file.path}
        block={block}
        onToggle={onToggle}
        scope={scope}
        fileStatus={fileStatusByPath.get(file.path)}
        parsedFile={parsedHunkFiles.get(file.path)}
        agentLines={snapshot.agent_lines[file.path]}
        busy={busy}
        onStageFile={onStageFile}
        onApplyHunk={onApplyHunk}
      />
      {block?.expanded && canCompare(file) && (
        <ReviewImage comparison={comparison} path={file.path} oldPath={file.oldPath} />
      )}
    </>
  );

  const emptyCopy =
    mode === "changes"
      ? {
          title: "No agent changes in this scope",
          description:
            scope.kind === "turn"
              ? "This turn did not edit any tracked or untracked files. Switch to Session changes or /git to inspect the repository."
              : "No agent-authored edits recorded in this session yet. Switch to /git to inspect uncommitted repository changes.",
        }
      : {
          title: scope.kind === "staged" ? "No staged changes" : "No changes",
          description:
            scope.kind === "staged"
              ? "Stage files or hunks from Unstaged to prepare your commit."
              : "Working tree matches the selected base.",
        };

  return (
    <DiffReviewBody>
      <DiffReviewSidebar>
        {mode === "git" ? (
          <ReviewGitSidebar
            filtered={hideTests && snapshot.files.some((file) => isTestFile(file.path))}
            files={hideTests ? snapshot.files.filter((file) => !isTestFile(file.path)) : snapshot.files}
            busy={busy}
            onSelectFile={(path) => {
              actions.selectFile(path);
              if (virtual) setSelected({ path });
            }}
            onStageFile={onStageFile}
            onStageAll={onStageAll}
            onDiscardFile={onDiscardFile}
          />
        ) : (
          <DiffReviewFileTree />
        )}
      </DiffReviewSidebar>

      {virtual ? (
        <LargeDiffFiles
          key={String(diffFilesCollapsed)}
          collapsed={diffFilesCollapsed}
          controls={controls}
          match={activeSearchMatch}
          selected={selected}
        />
      ) : (
        <DiffReviewFiles
          className="[&_[data-search-hit]]:outline-2 [&_[data-search-hit]]:outline-offset-[-2px] [&_[data-search-hit]]:outline-foreground"
          empty={
            <DiffReviewEmpty>
              <DiffReviewEmptyTitle>{emptyCopy.title}</DiffReviewEmptyTitle>
              <DiffReviewEmptyDescription>{emptyCopy.description}</DiffReviewEmptyDescription>
            </DiffReviewEmpty>
          }
          renderItem={(file: ReviewFile) => (
            <div className="flex flex-col">
              {controls(file)}
              <DiffReviewFile file={file} />
            </div>
          )}
        />
      )}
    </DiffReviewBody>
  );
}
