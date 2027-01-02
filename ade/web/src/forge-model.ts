// What the forge page, Git actions and linked items work out without asking Rust: which Git actions a checkout offers,
// how a link or an artifact may open, and what a watch says. The lists have forge-list-model.ts.
import type { DiffComment } from "@rokartur/ui/diff-review";
import type { ForgeCheck, ForgeGitStatus, ForgeKind, ForgeLineComment, ForgeWatchState } from "./forge-ipc";
import { msg, translate } from "./internationalization";

/** What Rust says of a watch that has only begun. The row already says "Watching", so there is no more to add. */
export const WATCHING = "Watching.";

/** The key a watch is told apart by: the session it wakes and the pull request it reads. */
export const watchKey = (session: string, number: number) => `${session}#${number}`;

/**
 * What a watch says beside its button: what it last did, or why it waits, while it runs; why it ended after it did.
 * Empty when there is nothing to add. What Rust says is plain text, shown as text.
 */
export function watchNote(state: ForgeWatchState | undefined, ended: string | undefined): string {
  if (state?.watching) return state.status === WATCHING ? "" : state.status;
  return ended ? translate("The watch ended: {reason}", { reason: ended }) : "";
}

/** Whether a link someone else wrote opens: a custom scheme or a file URL opened on a click can run code. */
export function isWeb(url: string) {
  return ["https://", "http://", "mailto:"].some((scheme) => url.startsWith(scheme));
}

/** A click on a pull request link opens it in the app when the setting says so; with Cmd or Ctrl, in the browser. */
export function forgeOpensInApp(
  event: { metaKey: boolean; ctrlKey: boolean },
  settings: { pr_links_open_in_app: boolean },
) {
  return settings.pr_links_open_in_app && !event.metaKey && !event.ctrlKey;
}

/** The pull request or issue a pasted URL or `#number` names. */
export function parseItemUrl(text: string): { kind: ForgeKind; number: number } | null {
  const trimmed = text.trim();
  const bare = /^#?(\d+)$/.exec(trimmed);
  if (bare) return { kind: "pull_requests", number: Number(bare[1]) };
  const found =
    /\/(pull|pulls|pull-requests|merge_requests|pullrequest|issues|_workitems\/edit)\/(\d+)(?:[/?#]|$)/.exec(trimmed);
  if (!found || !isWeb(trimmed)) return null;
  const kind = found[1] === "issues" || found[1] === "_workitems/edit" ? "issues" : "pull_requests";
  return { kind, number: Number(found[2]) };
}

/** What is wrong with the text of the dialog that links an item; empty while it can be linked. */
export function linkRefusal(text: string) {
  if (!text.trim()) return "Paste a pull request URL or enter 123 / #123.";
  return parseItemUrl(text) ? "" : "Use a pull request URL, 123, or #123.";
}

export function checksSummary(checks: ForgeCheck[]) {
  const passed = checks.filter((check) => check.outcome === "passed").length;
  const failed = checks.filter((check) => check.outcome === "failed").length;
  return translate("Checks: {passed} passed, {failed} failed, {running} running", {
    passed,
    failed,
    running: checks.length - passed - failed,
  });
}

/** The review's line comments from the comments drafted on the diff; the guide's notes and empty drafts stay out. */
export function lineComments(drafts: DiffComment[]): ForgeLineComment[] {
  return drafts
    .filter((draft) => !draft.id.startsWith("guide-") && draft.text.trim())
    .map((draft) => ({
      path: draft.path,
      line: draft.lines.end,
      // A range that starts on the other side has no number on this one.
      ...(draft.lines.start < draft.lines.end && draft.startSide === draft.side && { start_line: draft.lines.start }),
      side: draft.side,
      body: draft.text.trim(),
    }));
}

const ARTIFACT_POLICY = [
  "default-src 'none'",
  "script-src 'unsafe-inline'",
  "style-src 'unsafe-inline'",
  "img-src data: blob:",
  "font-src data:",
  "worker-src 'none'",
  "form-action 'none'",
  "base-uri 'none'",
].join("; ");

/**
 * The page an HTML artifact shows in: its source as text, or a preview in a frame that may run its scripts but has no
 * origin, no network and no way to navigate the app. The policy is T3 Code's.
 */
export function artifactDocument(html: string, preview: boolean) {
  const escaped = html.replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll('"', "&quot;");
  const content = preview
    ? `<iframe sandbox="allow-scripts" referrerpolicy="no-referrer" srcdoc="${escaped}" style="display:block;width:100%;height:100dvh;border:0"></iframe>`
    : `<pre style="margin:12px;font:13px/1.5 monospace">${escaped}</pre>`;
  return `<!doctype html><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${ARTIFACT_POLICY}"><meta name="viewport" content="width=device-width, initial-scale=1"><body style="margin:0">${content}`;
}

export type GitOffer =
  | "init"
  | "commit"
  | "commit_push"
  | "commit_branch"
  | "create_branch"
  | "push"
  | "pull"
  | "publish"
  | "create_pr";

export type GitOffers = {
  /** What the row itself does. */
  primary: GitOffer;
  /** Its menu: every action of a checkout with a remote, those with nothing to do disabled. */
  menu: { offer: GitOffer; disabled: boolean }[];
  /** Why push and PR are held back. */
  blocked: string;
};

/** What the Git actions row offers, as T3 Code's `resolveQuickAction` and `buildMenuItems` do. */
export function gitOffers(status: ForgeGitStatus): GitOffers {
  if (!status.repo) return { primary: "init", menu: [], blocked: "" };
  const changed = status.files.length > 0;
  const commit = { offer: "commit" as const, disabled: !changed };
  const { ahead, behind } = status;
  if (status.detached) {
    return {
      primary: changed ? "commit" : "create_branch",
      menu: [commit, { offer: "create_branch", disabled: false }],
      blocked: msg("HEAD is detached: create a branch to push or open a pull request."),
    };
  }
  if (!status.remote) {
    return {
      primary: changed ? "commit" : "publish",
      menu: [commit, { offer: "publish", disabled: false }],
      blocked: "",
    };
  }
  const unpushed = !status.upstream || ahead > 0;
  const menu: GitOffers["menu"] = [
    commit,
    { offer: "push", disabled: !unpushed || behind > 0 },
    { offer: "create_pr", disabled: status.on_default },
    { offer: "pull", disabled: !status.upstream },
  ];
  if (changed) return { primary: behind > 0 ? "commit" : "commit_push", menu, blocked: "" };
  if (behind > 0) return { primary: "pull", menu, blocked: "" };
  if (unpushed) return { primary: "push", menu, blocked: "" };
  return { primary: status.on_default ? "pull" : "create_pr", menu, blocked: "" };
}
