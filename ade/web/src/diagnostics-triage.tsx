// Triage from the window: the app writes the playbook and the machine facts, makes a session outside every project
// whose composer already names the playbook, and opens it. The user writes what went wrong after that line and picks
// the agent; nothing is sent before they do. Adapted from T3 Code, apps/web/src/hooks/useStartTriage.ts and
// apps/web/src/components/chat/TriageDraftHero.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc. Copyright (c) 2026
// T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useRef } from "react";
import { notify } from "./add-project-toasts";
import {
  ABOUT_KEY,
  diagnosticsAbout,
  errorText,
  prepareTriage,
  useDiagnosticsAbout,
  type DiagnosticsAbout,
} from "./diagnostics-ipc";
import { isTriagePrompt } from "./diagnostics-model";
import { InlineButton, Tip, useCopy } from "./diagnostics-parts";
import { msg, useTranslation, type Translate } from "./internationalization";

export { isTriagePrompt };

/** The palette's action. The palette runs `useStartTriage` for it. */
export const TRIAGE_ACTION = {
  id: "action:triage",
  label: msg("Triage an issue"),
  keywords: ["triage", "bug", "issue", "report", "broken", "debug", "help", "support"],
} as const;

/** Triage as a terminal starts it, when the app cannot say: the app's own name with the word. */
const FALLBACK_COMMAND = "Agent triage";
/** A wait shorter than this shows nothing: the session opens before a notice could be read. */
const NOTICE_AFTER_MS = 400;

let notices = 0;

async function terminalCommand(client: QueryClient): Promise<string> {
  try {
    const about = await client.fetchQuery<DiagnosticsAbout>({
      queryKey: ABOUT_KEY,
      queryFn: diagnosticsAbout,
      staleTime: Infinity,
    });
    return about.triage_command;
  } catch {
    return FALLBACK_COMMAND;
  }
}

function copyCommand(command: string, t: Translate) {
  void navigator.clipboard
    .writeText(command)
    .catch(() => notify({ type: "error", title: t("Could not copy. Type {command} instead.", { command }) }));
}

export interface StartTriage {
  /** The agent command of the session being made: the chat's, as a new session takes it. */
  readonly command: readonly string[];
  /** Shows the session. Its composer holds the prompt already: the app saved it as the session's draft. */
  readonly openSession: (id: string) => void;
  /** False when the user went elsewhere while the session was being made; it then stays closed. */
  readonly shouldOpen?: () => boolean;
}

/** Starts triage: no session opens twice for two clicks, and a failure says how to start it from a terminal. */
export function useStartTriage({ command, openSession, shouldOpen }: StartTriage): () => Promise<void> {
  const t = useTranslation();
  const client = useQueryClient();
  const running = useRef(false);
  return async () => {
    if (running.current) return;
    running.current = true;
    // The palette is closed by now, so a slow start says something where the user still looks.
    const id = `diagnostics-triage-${++notices}`;
    let shown = false;
    const pending = setTimeout(() => {
      shown = true;
      notify({ id, type: "loading", title: t("Starting triage…") });
    }, NOTICE_AFTER_MS);
    try {
      const made = await prepareTriage([...command]);
      await Promise.all([
        client.invalidateQueries({ queryKey: ["sidebar"] }),
        client.invalidateQueries({ queryKey: ["sessions"] }),
      ]);
      clearTimeout(pending);
      if (shown) notify({ id, type: "success", title: t("Triage session ready"), duration: 1_500 });
      if (shouldOpen?.() !== false) openSession(made.id);
    } catch (error) {
      clearTimeout(pending);
      const terminal = await terminalCommand(client);
      // With no session to show, the notice is the only place to point at the terminal.
      notify({
        id,
        type: "error",
        title: t("Could not start triage"),
        description: t("{description} Run {command} in a terminal on this machine instead.", {
          description: errorText(error) || t("An error occurred."),
          command: terminal,
        }),
        duration: Infinity,
        action: { label: t("Copy command"), onClick: () => copyCommand(terminal, t) },
      });
    } finally {
      running.current = false;
    }
  };
}

/** The empty session's heading for a triage session, in place of "What should we work on?". */
export function TriageHero() {
  const about = useDiagnosticsAbout();
  return <TriageHeroView version={about.data?.version ?? null} command={about.data?.triage_command ?? null} />;
}

export function TriageHeroView({ version, command }: { version: string | null; command: string | null }) {
  const t = useTranslation();
  const { copied, failed, copy } = useCopy(1_500);
  // The command is the app's own path and a word. In a narrow chat the path is cut short and the word stays.
  const word = command === null ? -1 : command.lastIndexOf(" ");
  return (
    // `welcome` is the one class index.css keeps in an empty chat: the heading stands where the welcome does and
    // takes its measure and its type. diagnostics.css says where the two differ.
    <div className="welcome" data-triage-hero>
      <h1>{t("What went wrong?")}</h1>
      {/* A div, not a paragraph: each tip draws its own box beside what it describes. */}
      <div data-line className="flex h-5 w-full min-w-0 items-center justify-center gap-1.5 text-sm">
        <Tip
          label={t(
            "The agent reads Agent's logs here, and asks before it downloads the source, applies a fix or posts anything.",
          )}
        >
          <span tabIndex={0} data-machine className="shrink-0 font-medium text-foreground">
            {t("This machine")}
            {version === null ? null : (
              <span data-version className="ml-1.5 text-muted">
                v{version}
              </span>
            )}
          </span>
        </Tip>
        {command === null ? null : (
          <>
            <span aria-hidden className="shrink-0 text-muted">
              ·
            </span>
            <Tip
              label={
                <>
                  {t("Copy command, for a terminal")}
                  <code className="mt-1 block font-mono text-xs break-all">{command}</code>
                </>
              }
            >
              <InlineButton tone="muted" size="inherit" className="min-w-0" onClick={() => copy(command)}>
                {copied ? (
                  t("Copied")
                ) : failed ? (
                  <span className="min-w-0 truncate">{t("Could not copy. Type {command} instead.", { command })}</span>
                ) : (
                  <>
                    <span className="shrink-0">{t("or run")}</span>
                    <code data-program className="ml-1 min-w-0 truncate font-mono text-xs">
                      {word < 0 ? command : command.slice(0, word)}
                    </code>
                    {word < 0 ? null : (
                      <code data-word className="shrink-0 font-mono text-xs whitespace-pre">
                        {command.slice(word)}
                      </code>
                    )}
                  </>
                )}
              </InlineButton>
            </Tip>
          </>
        )}
      </div>
    </div>
  );
}
