// "Copy prompt link", "Copy prompt link with repo and model" and "Copy session reference", after T3 Code's
// `apps/web/src/components/promptLinks/copyPromptLink.ts` and `apps/web/src/lib/copyThreadReference.ts` at 3f4e5a2.
// Each takes what it reads from the window as arguments, so the tests run them without a window.

import type { ToastOptions } from "@rokartur/ui/toast-stack";
import {
  buildThreadLink,
  PROMPT_LINK_MAX_PROMPT_LENGTH,
  promptLinkFor,
  readRepositoryUrl,
  trimMessageText,
  type PromptLinkRepository,
} from "./desktop-prompt-link";

/** What the copy commands read and write. */
export type CopyWorld = {
  /** The draft of the session's composer; null while it is not on screen. */
  draft: (session: string) => { text: string; provider: string | null; model: string | null } | null;
  /** The repository the session's checkout pushes to; null without one. */
  remote: (session: string) => Promise<{ host: string; owner: string; name: string } | null>;
  /** The pull requests and issues linked to the session. */
  links: (session: string) => Promise<readonly { kind: string; url: string }[]>;
  write: (text: string) => Promise<void>;
  notify: (notice: ToastOptions) => void;
};

const PROMPT_COPY_FAILED = "Could not copy the prompt link";
const NOTHING_COPIED = "Nothing was copied.";
/** How long T3 Code shows what "Copy thread reference" copied. */
export const REFERENCE_TOAST_MS = 2_500;

/** The repository a link may name for a checkout's remote; null for a host the links do not know. */
export function linkRepository(
  remote: { host: string; owner: string; name: string } | null,
): PromptLinkRepository | null {
  return remote === null ? null : readRepositoryUrl(`https://${remote.host}/${remote.owner}/${remote.name}`);
}

/** Why a draft has no link; null when it has one. */
export function promptLinkProblem(text: string): string | null {
  const trimmed = trimMessageText(text);
  if (trimmed.length > PROMPT_LINK_MAX_PROMPT_LENGTH) {
    return `This prompt is ${trimmed.length.toLocaleString("en-US")} characters long, and a link holds ${PROMPT_LINK_MAX_PROMPT_LENGTH.toLocaleString("en-US")}. Shorten it, then copy again. ${NOTHING_COPIED}`;
  }
  return promptLinkFor(trimmed) === null ? `Write a prompt in the composer first. ${NOTHING_COPIED}` : null;
}

/**
 * Copies a link that opens the session's draft as a new session's prompt: the prompt alone, or with the repository,
 * the agent and the model when `withContext`. The link never carries a permission mode or a branch.
 */
export async function copyPromptLink(session: string | null, withContext: boolean, world: CopyWorld): Promise<void> {
  const failed = (description: string) => world.notify({ type: "error", title: PROMPT_COPY_FAILED, description });
  const draft = session === null ? null : world.draft(session);
  if (session === null || draft === null) {
    return failed(`Open a session and write a prompt in its composer first. ${NOTHING_COPIED}`);
  }
  const problem = promptLinkProblem(draft.text);
  if (problem !== null) return failed(problem);
  let repository: PromptLinkRepository | null = null;
  let note = "";
  if (withContext) {
    repository = linkRepository(await world.remote(session).catch(() => null));
    if (repository === null) {
      note =
        "This session has no repository on a host Agent's links can name, so the link carries the prompt and the model only.";
    }
  }
  const link = withContext
    ? promptLinkFor(draft.text, {
        repository,
        provider: draft.provider,
        model: draft.provider === null ? null : draft.model,
      })
    : promptLinkFor(draft.text);
  if (link === null) return failed(`Write a prompt in the composer first. ${NOTHING_COPIED}`);
  try {
    await world.write(link);
  } catch (error) {
    return failed(`${String(error)} ${NOTHING_COPIED}`);
  }
  if (note) world.notify({ type: "info", title: "Prompt link copied", description: note });
}

/** What "Copy session reference" copies: the session's pull request when it has one, else the link that opens it. */
export async function sessionReference(
  session: string,
  links: CopyWorld["links"],
): Promise<{ kind: "pull-request" | "session"; value: string }> {
  const linked = await links(session).catch(() => []);
  const pullRequest = linked.find((link) => link.kind === "pr" && link.url);
  return pullRequest
    ? { kind: "pull-request", value: pullRequest.url }
    : { kind: "session", value: buildThreadLink(session) };
}

export async function copySessionReference(session: string | null, world: CopyWorld): Promise<void> {
  if (session === null) {
    return world.notify({
      type: "error",
      title: "Failed to copy session",
      description: `Open a session first. ${NOTHING_COPIED}`,
    });
  }
  const reference = await sessionReference(session, world.links);
  const pullRequest = reference.kind === "pull-request";
  try {
    await world.write(reference.value);
  } catch (error) {
    return world.notify({
      type: "error",
      title: pullRequest ? "Failed to copy PR link" : "Failed to copy session",
      description: `${String(error)} ${NOTHING_COPIED}`,
    });
  }
  world.notify({
    type: "success",
    title: pullRequest ? "PR link copied" : "Session copied",
    description: reference.value,
    duration: REFERENCE_TOAST_MS,
  });
}
