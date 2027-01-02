import { Button } from "@rokartur/ui/button";
import { AlertDialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useRef, useState } from "react";
import { ChoiceSelect } from "./choice-select";
import { useFieldHeight } from "./field-height";
import { Icon } from "./icon";
import { msg, useTranslation } from "./internationalization";
import type {
  CommitError,
  CommitMode,
  CommitOutcome,
  CommitRequest,
  ReviewCommitResponse,
  ReviewSnapshot,
} from "./review-ipc";
import { needsCommitConfirmation, summarizeFiles, type CommitConfirmationRequirement } from "./review-model";

type ReviewCommitBarProps = {
  snapshot: ReviewSnapshot;
  busy: boolean;
  onCommit: (request: CommitRequest) => Promise<ReviewCommitResponse>;
  onRefresh: () => void;
};

/**
 * Commit confirmation bar with protected-branch / detached-HEAD / untracked-file confirmation dialog
 * and structured error recovery that preserves the user's message and staged state across failures.
 */
export function ReviewCommitBar({ snapshot, busy, onCommit, onRefresh }: ReviewCommitBarProps) {
  const t = useTranslation();
  const counts = summarizeFiles(snapshot.files);
  const [message, setMessage] = useState("");
  const field = useRef<HTMLTextAreaElement>(null);
  useFieldHeight(field, message);
  const [modeChoice, setModeChoice] = useState<"auto" | CommitMode["kind"]>("auto");
  const [picked, setPicked] = useState<string[]>([]);
  const paths = [...new Set(snapshot.files.map((file) => file.path))];
  const selected = picked.filter((path) => paths.includes(path));
  const [submitting, setSubmitting] = useState(false);
  const [confirming, setConfirming] = useState<CommitConfirmationRequirement | null>(null);
  const [commitError, setCommitError] = useState<CommitError | null>(null);
  const [lastOutcome, setLastOutcome] = useState<CommitOutcome | null>(null);
  const [showDetail, setShowDetail] = useState(false);

  const effectiveMode: CommitMode =
    modeChoice === "paths"
      ? { kind: "paths", paths: selected }
      : modeChoice === "staged" || (modeChoice === "auto" && counts.staged > 0)
        ? { kind: "staged" }
        : { kind: "all" };

  const executeCommit = async (overrides?: {
    allowProtected?: boolean;
    allowDetached?: boolean;
    ignoreBranch?: boolean;
  }) => {
    setSubmitting(true);
    setCommitError(null);
    setLastOutcome(null);
    try {
      const response = await onCommit({
        message,
        mode: effectiveMode,
        expected_branch: overrides?.ignoreBranch || snapshot.detached ? null : snapshot.branch || null,
        allow_protected_branch: overrides?.allowProtected ?? false,
        allow_detached_head: overrides?.allowDetached ?? false,
      });
      if (response.status === "committed") {
        setMessage("");
        setPicked([]);
        setLastOutcome(response);
        setShowDetail(false);
      } else {
        if (response.kind === "protected_branch_confirmation_required") {
          const branch = response.current_branch || snapshot.branch;
          setConfirming({
            reason: "protected_branch",
            title: t("Commit directly to {branch}?", { branch }),
            description: response.message,
            confirmLabel: t("Commit to {branch}", { branch }),
          });
        } else if (response.kind === "detached_head_confirmation_required") {
          setConfirming({
            reason: "detached_head",
            title: t("Commit on detached HEAD?"),
            description: t(response.message),
            confirmLabel: t("Commit on detached HEAD"),
          });
        } else {
          setCommitError(response);
          setShowDetail(response.kind === "hook_failed" || response.kind === "unresolved_conflicts");
        }
      }
    } catch (error: unknown) {
      setCommitError({
        kind: "git_failed",
        message: msg("Commit request failed."),
        detail: String(error),
        preserved: msg("Your commit message and staged changes were preserved."),
        recovery_hint: msg("Check that the repository is accessible, refresh status, and retry."),
        current_branch: snapshot.branch || null,
        conflicted_files: snapshot.conflicts,
      });
    } finally {
      setSubmitting(false);
    }
  };

  const handleCommitClick = () => {
    if (!message.trim()) {
      setCommitError({
        kind: "empty_message",
        message: msg("Write a commit message before committing."),
        detail: "",
        preserved: msg("Your staged and unstaged changes were not modified."),
        recovery_hint: msg("Add a summary line above, then click Commit."),
        current_branch: snapshot.branch || null,
        conflicted_files: [],
      });
      return;
    }
    const req = needsCommitConfirmation(snapshot, effectiveMode);
    if (req) {
      setConfirming(req);
      return;
    }
    void executeCommit();
  };

  const handleConfirm = () => {
    const reason = confirming?.reason;
    setConfirming(null);
    void executeCommit({
      allowProtected: reason === "protected_branch",
      allowDetached: reason === "detached_head",
    });
  };

  const disabled =
    busy ||
    submitting ||
    counts.total === 0 ||
    counts.conflicted > 0 ||
    (effectiveMode.kind === "paths" && !selected.length) ||
    (effectiveMode.kind === "staged" && counts.staged === 0);
  const primaryLabel =
    effectiveMode.kind === "paths"
      ? t("Commit selected ({count})", { count: selected.length })
      : effectiveMode.kind === "staged"
        ? t("Commit staged ({count})", { count: counts.staged })
        : t("Commit all ({count})", { count: counts.total });

  return (
    <div
      className="flex flex-none flex-col gap-2 border-t border-border-subtle px-3 py-2 text-xs"
      data-testid="review-commit-bar"
    >
      {commitError && (
        <div
          role="alert"
          data-testid="review-commit-error"
          className="flex flex-col gap-1.5 rounded-panel bg-danger/8 p-2.5 text-xs dark:bg-danger/16"
        >
          <div className="flex items-start gap-2">
            <Icon name="circle-alert" className="mt-0.5 size-4 shrink-0 text-danger" />
            <div className="min-w-0 flex-1">
              <p className="font-medium text-danger">{t(commitError.message)}</p>
              <p className="mt-0.5 text-secondary">{t(commitError.preserved)}</p>
              <p className="mt-0.5 text-secondary">{t(commitError.recovery_hint)}</p>
            </div>
          </div>

          {commitError.conflicted_files.length > 0 && (
            <ul className="list-disc pl-6 font-mono text-2xs text-danger">
              {commitError.conflicted_files.map((file) => (
                <li key={file}>{file}</li>
              ))}
            </ul>
          )}

          {commitError.detail && (
            <div>
              <button
                type="button"
                onClick={() => setShowDetail((v) => !v)}
                className="text-[11px] font-medium text-secondary underline"
              >
                {showDetail ? t("Hide git output") : t("Show git output")}
              </button>
              {showDetail && (
                <pre
                  tabIndex={0}
                  role="group"
                  aria-label={t("Git output")}
                  className="mt-1 max-h-32 overflow-auto rounded-control bg-background p-2 font-mono text-2xs whitespace-pre-wrap text-foreground"
                >
                  {commitError.detail}
                </pre>
              )}
            </div>
          )}

          <div className="flex flex-wrap items-center gap-1.5 pt-0.5">
            {commitError.kind === "branch_mismatch" ? (
              <Button
                size="sm"
                onClick={() => {
                  setCommitError(null);
                  onRefresh();
                }}
              >
                {t("Refresh on {branch}", { branch: commitError.current_branch || "HEAD" })}
              </Button>
            ) : (
              <Button size="sm" disabled={submitting} onClick={handleCommitClick}>
                {t("Retry commit")}
              </Button>
            )}
            <Button variant="ghost" size="sm" onClick={onRefresh}>
              {t("Refresh status")}
            </Button>
            <Button variant="ghost" size="sm" onClick={() => setCommitError(null)}>
              {t("Dismiss")}
            </Button>
          </div>
        </div>
      )}

      {lastOutcome && (
        <div
          role="status"
          data-testid="review-commit-success"
          className="flex items-center gap-2 rounded-panel bg-success/8 px-2.5 py-1.5 text-xs dark:bg-success/16"
        >
          <Icon name="circle-check" className="size-3.5 shrink-0 text-success glow" />
          <span className="truncate">
            {t("Committed")} <span className="font-mono font-medium">{lastOutcome.short_sha}</span>:{" "}
            {lastOutcome.subject}
          </span>
          <button
            type="button"
            aria-label={t("Dismiss commit notice")}
            onClick={() => setLastOutcome(null)}
            className="ml-auto text-secondary hover:text-foreground"
          >
            <Icon name="close" className="size-3" />
          </button>
        </div>
      )}

      {effectiveMode.kind === "paths" && (
        <fieldset disabled={busy || submitting} className="max-h-32 overflow-auto">
          <legend>{t("Files to commit")}</legend>
          {paths.map((path) => (
            <label key={path} className="flex items-center gap-2">
              <input
                type="checkbox"
                checked={selected.includes(path)}
                onChange={(event) =>
                  setPicked(event.target.checked ? [...selected, path] : selected.filter((item) => item !== path))
                }
              />
              <span className="truncate">{path}</span>
            </label>
          ))}
        </fieldset>
      )}
      <div className="flex flex-wrap items-end justify-end gap-2">
        <textarea
          ref={field}
          aria-label={t("Commit message")}
          rows={1}
          placeholder={counts.conflicted > 0 ? t("Resolve conflicts first") : t("Commit message")}
          value={message}
          onChange={(event) => {
            setMessage(event.target.value);
            if (commitError?.kind === "empty_message") setCommitError(null);
          }}
          onKeyDown={(event) => {
            if ((event.metaKey || event.ctrlKey) && event.key === "Enter") {
              event.preventDefault();
              if (!disabled) handleCommitClick();
            }
          }}
          className="field field-sizing-content max-h-40 min-h-8 min-w-48 flex-1 resize-none rounded-control border px-2.5 py-1.75 text-xs text-foreground placeholder:text-muted"
        />
        <div className="flex flex-none items-center gap-2">
          <ChoiceSelect
            label={t("Commit scope")}
            value={effectiveMode.kind}
            disabled={submitting}
            onChange={setModeChoice}
            className="h-8 min-h-8 text-xs"
            options={[
              { value: "staged", label: `${t("Staged")} (${counts.staged})`, disabled: counts.staged === 0 },
              { value: "paths", label: `${t("Selected files")} (${selected.length})` },
              { value: "all", label: `${t("All changes")} (${counts.total})` },
            ]}
          />
          <Button disabled={disabled} onClick={handleCommitClick} className="h-8 min-h-8 text-xs">
            <Icon name="git-commit-horizontal" className="size-3.5" />
            {submitting ? t("Committing…") : primaryLabel}
          </Button>
        </div>
      </div>

      <AlertDialog open={confirming !== null} onOpenChange={(open) => !open && setConfirming(null)}>
        <DialogPopup className="max-w-md">
          <DialogHeader title={confirming?.title ?? t("Confirm commit")} description={confirming?.description ?? ""} />
          <DialogBody>
            <div className="flex flex-col gap-3">
              <div className="rounded-control bg-surface-muted p-2 font-mono text-xs whitespace-pre-wrap text-foreground">
                {message.trim()}
              </div>
              <div className="flex items-center justify-end gap-2">
                <Button variant="ghost" size="sm" onClick={() => setConfirming(null)}>
                  {t("Cancel")}
                </Button>
                <Button size="sm" onClick={handleConfirm}>
                  {confirming?.confirmLabel ?? t("Confirm commit")}
                </Button>
              </div>
            </div>
          </DialogBody>
        </DialogPopup>
      </AlertDialog>
    </div>
  );
}
