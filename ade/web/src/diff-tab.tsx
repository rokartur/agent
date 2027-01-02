import { DiffVoice } from "./review-voice";
import { canCompare, ReviewImage, type Comparison } from "./review-image";
import { devicePreferences, useDevicePreferences } from "./settings-store";
import { Button } from "@rokartur/ui/button";
import { DiffReviewBody, DiffReviewRoot, useDiffReviewSurface, type ReviewFile } from "@rokartur/ui/diff-review";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { coalesceRefresh, pathInFolder, reviewPath, type DiffRequest } from "./diff-request";
import { DiffPreview } from "./recorded-diff";
import { DiffFileTree, FilesHeader } from "./diff-file-tree";
import { useReviewQueue } from "./file-review";
import { DiffHeader } from "./diff-header";
import { LargeDiffFiles, usePreferredWrap } from "./diff-large";
import type { DiffBlock } from "./diff-large-model";
import { useRevealedLines } from "./diff-revealed";
import { ExplorerColumn } from "./file-explorer-pane";
import { FindBar } from "./find-bar";
import { Icon } from "./icon";
import { PanelLoading } from "./panel-loading";
import { useTranslation } from "./internationalization";
import { useFinish } from "./review-finish";
import { readTextFile, type SessionInfo } from "./ipc";
import { onRecords } from "./live";
import { ReviewCommitBar } from "./review-commit-bar";
import { HunkActions, ReviewFileHeader, ReviewGitSidebar } from "./review-git-panel";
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
  chosenScope,
  defaultScopeForMode,
  findDiffMatches,
  isTestFile,
  modeOf,
  parseGitPatch,
  parseGitPatchWithHunks,
  relocateComments,
  scopeKey,
  snapshotNotes,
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
  /** A paired device reads and comments; the repository changes only in the computer's window. */
  readOnly?: boolean;
};

const TREE_KEY = "ade.diff.fileTree";
const SCOPE_KEY = "ade.diff.scope";

export function DiffTab({
  request,
  onTaken,
  onWorktreeRemoved,
  session,
  initialMode,
  initialScope = request ? { kind: "session" } : undefined,
  onEvalBuilder,
  onSendPrompt,
  client = tauriReviewClient,
  readOnly = false,
}: DiffTabProps) {
  const t = useTranslation();
  const containerRef = useRef<HTMLDivElement>(null);
  const queryClient = useQueryClient();

  const [opening, setOpening] = useState(request);
  const [scope, setScope] = useState<DiffScope>(
    () =>
      initialScope ?? (initialMode ? defaultScopeForMode(initialMode) : chosenScope(localStorage.getItem(SCOPE_KEY))),
  );
  const mode = modeOf(scope);
  const [checkout, setCheckout] = useState<string | null>(null);
  const { diffLayout, diffColorScheme, diffFilesCollapsed, diffIgnoreWhitespace } = useDevicePreferences();
  // Git cannot apply a change whose whitespace lines were left out.
  const byHunk = scope.kind === "unstaged" || scope.kind === "staged";
  const ignoreWhitespace = diffIgnoreWhitespace && !byHunk;
  // A press folds or opens every file anew, those opened one by one since included.
  const [fold, setFold] = useState({ folded: diffFilesCollapsed, presses: 0 });
  const [preferred, prefer] = useState(diffFilesCollapsed);
  if (preferred !== diffFilesCollapsed) {
    prefer(diffFilesCollapsed);
    setFold({ folded: diffFilesCollapsed, presses: fold.presses + 1 });
  }
  const [tree, setTree] = useState(() => localStorage.getItem(TREE_KEY) === "true");
  const [hideTests, setHideTests] = useState(false);
  const [markWhitespace, setMarkWhitespace] = useState(false);
  const [committing, setCommitting] = useState(false);
  const [finding, setFinding] = useState(false);
  const [findQuery, setFindQuery] = useState("");
  const [findIndex, setFindIndex] = useState(0);
  const findField = useRef<HTMLInputElement>(null);
  useEffect(() => findField.current?.select(), [finding]);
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
    setScope({ kind: "session" });
    setCheckout(null);
    setHideTests(false);
    setFinding(false);
    setActionError(null);
    if (scope.kind === "session" && checkout === null) {
      // The pane is already on this query, so switching tabs won't fetch it.
      void snapshotQuery.refetch({ cancelRefetch: false });
    }
    onTaken?.(request);
  }, [request, onTaken, session.id, scope, checkout, snapshotQuery.refetch]);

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
      findField.current?.select();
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
  const parsedFiles = useMemo(
    // The host appends untracked files after git's own list; here all of them stand in git's order.
    () => parseGitPatch(snapshot?.patch ?? "").sort((left, right) => (left.path < right.path ? -1 : 1)),
    [snapshot?.patch],
  );
  // Only a diff that ends in the thread's own files on this device has their other lines at hand.
  const onDisk =
    !readOnly &&
    checkout === null &&
    !session.remote_cwd &&
    !session.command.includes("--on") &&
    !["staged", "commit"].includes(scope.kind);
  const prefix = snapshot?.path_prefix;
  const read = useMemo(() => {
    if (!onDisk || prefix === undefined) return;
    return async (path: string) => {
      const inside = pathInFolder(path, prefix);
      if (inside === undefined) throw new Error(t("The file is outside this thread's folder."));
      return readTextFile(session.id, inside);
    };
  }, [onDisk, prefix, session.id, t]);
  const { files: allDiffFiles, gaps } = useRevealedLines(parsedFiles, read);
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
    if (!opening || !snapshot || scope.kind !== "session" || checkout !== null) return;
    return reviewPath(
      opening.path,
      session.remote_cwd ?? session.cwd,
      snapshot.checkout_path || snapshot.repo_root,
      visibleFiles.map((file) => file.path),
    );
  }, [opening, session.cwd, session.remote_cwd, scope.kind, checkout, snapshot, visibleFiles]);
  waiting.current = !!opening && !targetPath;
  const recorded = opening && !targetPath && (
    <section
      aria-label={t("Recorded change")}
      className="max-h-64 shrink-0 overflow-auto border-b border-border p-2 text-xs"
    >
      <div className="mb-1 flex items-center justify-between gap-2">
        <p role="status">
          {t("Showing the change recorded in this conversation. The file isn’t in the current diff.")}
        </p>
        <Button size="sm" variant="ghost" onClick={() => setOpening(undefined)}>
          {t("Dismiss")}
        </Button>
      </div>
      <DiffPreview diff={opening.change} />
    </section>
  );

  const review = useReviewQueue(session.id, activeScopeKey, client, onSendPrompt);
  const { comments: rawComments, replace: setComments } = review;
  const comments = useMemo(() => relocateComments(rawComments, allDiffFiles), [rawComments, allDiffFiles]);
  // The composer sends the comments, so the lines it names follow the diff.
  useEffect(() => {
    if (comments.some((comment, index) => comment !== rawComments[index])) setComments(comments);
  }, [comments, rawComments, setComments]);

  const searchMatches = useMemo(
    () => (finding ? findDiffMatches(visibleFiles, findQuery) : []),
    [finding, visibleFiles, findQuery],
  );
  const activeSearchMatch = searchMatches.length > 0 ? searchMatches[findIndex % searchMatches.length] : null;

  const chooseScope = (next: DiffScope) => {
    setOpening(undefined);
    setActionError(null);
    setScope(next);
    // A commit or an earlier turn is looked up once; the next diff opens on what stays true.
    if (next.kind !== "commit" && !(next.kind === "turn" && next.turn_index !== null))
      localStorage.setItem(SCOPE_KEY, next.kind);
    // What the agent changed is read in the thread's own folder.
    if (modeOf(next) === "changes") setCheckout(null);
  };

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
      if (!client.runCommand) throw new Error(t("Thread commands are unavailable."));
      const reply = await client.runCommand(session.id, text);
      if (!reply.started) throw new Error(reply.text || t("The thread did not start a review."));
    },
    onError: (error, text) =>
      setActionError(
        t("Could not run {command}: {error}", {
          command: text,
          error: error instanceof Error ? error.message : String(error),
        }),
      ),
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

  const finish = useFinish(session.id, (repo) => onWorktreeRemoved?.(repo));

  if (snapshotQuery.isError) {
    return (
      <div role="alert" className="flex flex-col gap-3 p-4 text-sm">
        <p className="font-medium text-danger">{String(snapshotQuery.error)}</p>
        {recorded}
        <p className="text-xs text-secondary">
          {t("Your draft review comments were preserved. Reset the comparison base or refresh to recover.")}
        </p>
        <div className="flex flex-wrap items-center gap-2">
          {scope.kind === "branch" && scope.against && (
            <Button size="sm" onClick={() => setScope({ kind: "branch", against: null })}>
              {t("Compare with start commit")}
            </Button>
          )}
          {scope.kind === "commit" && (
            <Button size="sm" onClick={() => setScope({ kind: "uncommitted" })}>
              {t("Back to uncommitted changes")}
            </Button>
          )}
          <Button variant="ghost" size="sm" onClick={refreshAll}>
            {t("Retry")}
          </Button>
        </div>
      </div>
    );
  }

  if (snapshot === null) {
    return (
      <div className="flex h-full flex-col items-center justify-center gap-2 p-6 text-center text-sm">
        {recorded}
        <p className="text-xs text-muted/70">
          {t("Turn diffs are unavailable because this project is not a git repository.")}
        </p>
      </div>
    );
  }

  if (!snapshot) return <PanelLoading kind="diff" label={t("Loading diff…")} />;

  const fileStatusByPath = new Map<string, FileStatusEntry>(snapshot.files.map((file) => [file.path, file]));
  const checkouts = checkoutsQuery.data ?? [];
  const served = session.command[1] === "serve";
  const hostOption = session.command.indexOf("--on");
  const remote = served && hostOption >= 0 && session.command[hostOption + 1] !== "local";
  const current = checkout === null || checkouts.some((entry) => entry.path === checkout && entry.is_current);
  const wrongCheckout = served && (remote || !current);
  const commits = !readOnly && (scope.kind === "uncommitted" || byHunk);
  const ends =
    mode === "git" &&
    current &&
    !remote &&
    !session.remote_cwd &&
    !!session.branch &&
    !!session.project &&
    session.project !== session.cwd &&
    !!onWorktreeRemoved;
  const notes = snapshotNotes(snapshot);
  const problem = actionError ?? finish.error;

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
      {finish.dialog}
      <DiffReviewRoot
        files={visibleFiles}
        view={diffLayout === "split" ? "split" : "unified"}
        onViewChange={(view) => devicePreferences.set({ diffLayout: view === "split" ? "split" : "stacked" })}
        largeDiffLines={Number.MAX_SAFE_INTEGER}
        readOnly
        comments={comments}
        onCommentsChange={setComments}
        author={{ name: t("You") }}
        className="min-h-0 flex-1"
      >
        <DiffHeader
          session={session.id}
          snapshot={snapshot}
          scope={scope}
          onScope={chooseScope}
          checkouts={mode === "git" ? checkouts : []}
          checkout={checkout}
          onCheckout={(path) => {
            setOpening(undefined);
            setActionError(null);
            setCheckout(path);
          }}
          loading={snapshotQuery.isFetching}
          onRefresh={refreshAll}
          folded={fold.folded}
          onFold={(folded) => setFold({ folded, presses: fold.presses + 1 })}
          ignoreWhitespace={ignoreWhitespace}
          onIgnoreWhitespace={
            byHunk ? undefined : (diffIgnoreWhitespace) => devicePreferences.set({ diffIgnoreWhitespace })
          }
          tests={
            allDiffFiles.some((file) => isTestFile(file.path))
              ? { hidden: hideTests, count: hiddenTestCount, toggle: () => setHideTests((hidden) => !hidden) }
              : undefined
          }
          tree={tree}
          onTree={() => {
            setTree(!tree);
            localStorage.setItem(TREE_KEY, String(!tree));
          }}
          more={{
            onFind: () => setFinding(true),
            markWhitespace,
            onMarkWhitespace: () => setMarkWhitespace((marked) => !marked),
            commit: commits ? { shown: committing, toggle: () => setCommitting(!committing) } : undefined,
            review:
              served && !remote && scope.kind === "uncommitted"
                ? {
                    disabled: command.isPending || !current || snapshot.files.length === 0,
                    run: () => {
                      setActionError(null);
                      command.mutate("/code-review");
                    },
                  }
                : undefined,
            evalDisabled: command.isPending || (wrongCheckout && !onEvalBuilder),
            onEval: handleEvalBuilder,
            finish: ends
              ? { disabled: mutating || finish.pending, run: (merge) => void finish.finish(merge) }
              : undefined,
          }}
        />
        {problem && (
          <div
            role="alert"
            data-testid="review-action-error"
            className="flex flex-none items-center gap-2 border-b border-danger/30 bg-danger/8 px-3 py-1.5 text-xs text-danger dark:bg-danger/16"
          >
            <Icon name="circle-alert" className="size-3.5 shrink-0" />
            <span className="min-w-0 flex-1 whitespace-pre-wrap">{problem}</span>
            <Button variant="ghost" size="xs" onClick={refreshAll}>
              {t("Refresh")}
            </Button>
            <Button
              variant="ghost"
              size="xs"
              onClick={() => {
                setActionError(null);
                finish.forget();
              }}
            >
              {t("Dismiss")}
            </Button>
          </div>
        )}
        {recorded}
        {notes && (
          <p role="status" className="flex-none border-b border-border-subtle px-3 py-1.5 text-2xs text-muted">
            {notes}
          </p>
        )}

        {finding && (
          <div className="relative h-0 flex-none">
            <FindBar
              label={t("Find in diff")}
              inputRef={findField}
              query={findQuery}
              matches={{
                active: searchMatches.length && (findIndex % searchMatches.length) + 1,
                total: searchMatches.length,
              }}
              onQuery={(next) => {
                setFindQuery(next);
                setFindIndex(0);
              }}
              onStep={(delta) =>
                searchMatches.length &&
                setFindIndex((current) => (current + delta + searchMatches.length) % searchMatches.length)
              }
              onClose={() => {
                setFinding(false);
                setFindIndex(0);
                containerRef.current?.focus();
              }}
            />
          </div>
        )}

        <DiffReviewBodyWithControls
          needle={finding ? findQuery.trim() : ""}
          markWhitespace={markWhitespace}
          target={targetPath}
          onRevealed={() => setOpening(undefined)}
          fold={fold}
          tree={tree}
          hideTests={hideTests}
          hiddenTests={hiddenTestCount}
          onShowTests={() => setHideTests(false)}
          gaps={gaps}
          comparison={{ id: session.id, scope, checkout, revision: snapshotQuery.dataUpdatedAt }}
          scope={scope}
          snapshot={snapshot}
          readOnly={readOnly}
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

      {commits && committing && (
        <ReviewCommitBar snapshot={snapshot} busy={mutating} onCommit={handleCommit} onRefresh={refreshAll} />
      )}
    </div>
  );
}

function DiffReviewBodyWithControls({
  fold,
  tree,
  needle,
  markWhitespace,
  hideTests,
  hiddenTests,
  onShowTests,
  gaps,
  comparison,
  target,
  onRevealed,
  scope,
  snapshot,
  readOnly,
  fileStatusByPath,
  parsedHunkFiles,
  activeSearchMatch,
  busy,
  onStageFile,
  onStageAll,
  onDiscardFile,
  onApplyHunk,
}: {
  fold: { folded: boolean; presses: number };
  tree: boolean;
  needle: string;
  markWhitespace: boolean;
  hideTests: boolean;
  hiddenTests: number;
  onShowTests: () => void;
  gaps: ReturnType<typeof useRevealedLines>["gaps"];
  comparison: Comparison;
  target?: string;
  onRevealed: () => void;
  scope: DiffScope;
  snapshot: ReviewSnapshot;
  readOnly: boolean;
  fileStatusByPath: Map<string, FileStatusEntry>;
  parsedHunkFiles: Map<string, ParsedGitFile>;
  activeSearchMatch: DiffSearchMatch | null;
  busy: boolean;
  onStageFile: (path: string, staged: boolean) => void;
  onStageAll: (staged: boolean) => void;
  onDiscardFile: (path: string, untracked: boolean) => void;
  onApplyHunk: (patch: string, action: HunkAction) => void;
}) {
  const t = useTranslation();
  const { state, actions } = useDiffReviewSurface();
  usePreferredWrap();
  const [selected, setSelected] = useState<{ path: string } | null>(null);
  const [closed, setClosed] = useState<ReadonlySet<string>>(new Set());
  useLayoutEffect(() => {
    if (!target) return;
    const file = state.review.files.find((entry) => entry.path === target);
    if (!file) return;
    setSelected({ path: target });
    actions.selectFile(file.id);
    onRevealed();
  }, [target, onRevealed, actions, state.review.files]);

  const header = (file: ReviewFile, block: DiffBlock, onToggle: () => void) => (
    <ReviewFileHeader
      block={block}
      onToggle={onToggle}
      scope={scope}
      fileStatus={fileStatusByPath.get(file.path)}
      agentLines={snapshot.agent_lines[file.path]}
      busy={busy}
      onStageFile={readOnly ? undefined : onStageFile}
    />
  );
  const preview = (file: ReviewFile) =>
    canCompare(file) && <ReviewImage comparison={comparison} path={file.path} oldPath={file.oldPath} />;

  const hunkActions = (file: ReviewFile, block: DiffBlock) => (
    <HunkActions
      block={block}
      scope={scope}
      fileStatus={fileStatusByPath.get(file.path)}
      parsedFile={parsedHunkFiles.get(file.path)}
      busy={busy}
      onApplyHunk={onApplyHunk}
    />
  );
  const files = hideTests ? snapshot.files.filter((file) => !isTestFile(file.path)) : snapshot.files;
  const staging = !readOnly && (scope.kind === "uncommitted" || scope.kind === "unstaged" || scope.kind === "staged");
  const select = (path: string) => {
    actions.selectFile(path);
    setSelected({ path });
  };
  return (
    <DiffReviewBody className="relative overflow-hidden">
      {state.review.files.length > 0 ? (
        <LargeDiffFiles
          key={fold.presses}
          collapsed={fold.folded}
          header={header}
          preview={preview}
          gaps={gaps}
          hunkActions={readOnly ? undefined : hunkActions}
          match={activeSearchMatch}
          selected={selected}
          needle={needle}
          markWhitespace={markWhitespace}
          agentLines={snapshot.agent_lines}
        />
      ) : (
        <div className="flex min-w-0 flex-1 flex-col items-center justify-center gap-2 overflow-y-auto px-5 text-center text-xs text-muted/70">
          {hiddenTests > 0 ? (
            <>
              <p>{t(hiddenTests === 1 ? "1 test file hidden" : "{count} test files hidden", { count: hiddenTests })}</p>
              <Button variant="secondary" size="sm" onClick={onShowTests}>
                {t("Show test files")}
              </Button>
            </>
          ) : (
            <p>
              {t(
                scope.kind === "turn" && !snapshot.turns.length
                  ? "No completed turns yet."
                  : "No net changes in this selection.",
              )}
            </p>
          )}
        </div>
      )}
      {tree && (
        <ExplorerColumn
          label={t("Changed files")}
          resize={t("Resize changed files")}
          widthKey="ade.diff.fileTreeWidth"
          part={0.4}
        >
          <div className="flex h-full flex-col">
            <FilesHeader files={staging ? files : state.review.files} closed={closed} onClosed={setClosed} />
            <div className="min-h-0 flex-1 overflow-y-auto px-1.5 pb-1.5">
              {staging ? (
                <ReviewGitSidebar
                  filtered={files.length < snapshot.files.length}
                  files={files}
                  busy={busy}
                  onSelectFile={select}
                  onStageFile={onStageFile}
                  onStageAll={onStageAll}
                  onDiscardFile={onDiscardFile}
                  closed={closed}
                  onClosed={setClosed}
                />
              ) : (
                <DiffFileTree
                  files={state.review.files}
                  active={state.activeFile}
                  onSelect={({ path }) => select(path)}
                  closed={closed}
                  onClosed={setClosed}
                />
              )}
            </div>
          </div>
        </ExplorerColumn>
      )}
    </DiffReviewBody>
  );
}
