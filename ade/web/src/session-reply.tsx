import { Button } from "@rokartur/ui/button";
import { Dialog, DialogHeader, DialogBody, DialogPopup } from "@rokartur/ui/dialog";
import { SearchField } from "@rokartur/ui/search-field";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useVirtualizer } from "@tanstack/react-virtual";
import { useLayoutEffect, useRef, useState } from "react";
import type { SessionReply } from "./ipc";
import { accountLabels, useSessionPlugins } from "./plugin-status";
import { cliAccounts } from "./providers";
import { SessionGitPanel } from "./session-git";
import { isHistoryPage, SessionHistoryPanel } from "./session-history";
import { SessionWorkflowsPanel } from "./session-workflows";
import { SessionTasks } from "./session-tasks";

/** Private command replies never become conversation messages. */
export function SessionReplyDialog({
  session,
  command,
  reply,
  run,
  pending,
  error,
  close,
}: {
  session: string;
  command: string;
  reply: SessionReply & { localCopy?: "copied" | "failed" };
  run: (text: string) => void;
  pending: boolean;
  error: string;
  close: () => void;
}) {
  const [query, filter] = useState("");
  const [copyState, setCopyState] = useState<"idle" | "copying" | "copied" | "failed">(reply.localCopy ?? "idle");
  const ref = useRef<HTMLDivElement>(null);
  const plugins = useSessionPlugins(session);
  const labels = new Map(
    plugins.length
      ? cliAccounts(reply).map(
          (account) => [account.command, accountLabels(plugins, account.provider, account.name).join(" · ")] as const,
        )
      : [],
  );
  const allChoices = reply.panel?.rows ?? reply.choices;
  const choices = allChoices.filter((choice) =>
    [choice.label, "detail" in choice ? choice.detail : "", labels.get(choice.command)]
      .join(" ")
      .toLocaleLowerCase()
      .includes(query.toLocaleLowerCase()),
  );
  const virtual = useVirtualizer({
    count: choices.length,
    getScrollElement: () => ref.current,
    estimateSize: () => 40,
    overscan: 6,
    getItemKey: (index) => choices[index].command + "-" + index,
  });
  const confirming = command.startsWith("/worktree remove ");
  const confirmed = confirming && reply.choices.find((choice) => /^\/worktree confirm \d+$/.test(choice.command));
  const controls = useRef<HTMLDivElement>(null);
  const dialog = useRef<HTMLDivElement>(null);
  // The selected row is unmounted when the server replaces the list with a
  // confirmation. Keep focus in this private dialog, away from the prompt.
  useLayoutEffect(() => {
    if (confirmed && !pending) controls.current?.focus({ preventScroll: true });
  }, [confirmed, pending]);
  useHotkey(
    "D",
    (event) => {
      if (event.repeat || event.isComposing) return;
      if (confirmed) {
        run(confirmed.command);
        return;
      }
      const row = event.target instanceof Element ? event.target.closest<HTMLElement>("[data-index]") : null;
      if (!row || !ref.current?.contains(row)) return;
      const choice = choices[Number(row.dataset.index)];
      if (choice && "remove" in choice && choice.remove) run(choice.remove);
    },
    {
      target: dialog,
      enabled: !pending && (command === "/worktree" || !!confirmed),
      ignoreInputs: true,
      requireReset: true,
    },
  );
  const copy = async () => {
    if (copyState === "copying") return;
    setCopyState("copying");
    try {
      await navigator.clipboard.writeText(reply.copy ?? reply.text);
      setCopyState("copied");
    } catch {
      setCopyState("failed");
    }
  };
  const copied = reply.localCopy && copyState === "copied";
  const tasks = /^\/tasks(?:\s|$)/.test(command) && !reply.panel && !!reply.tasks?.length;
  if (command === "/git" && reply.git && !reply.panel) {
    return <SessionGitPanel session={session} initial={{ ...reply, git: reply.git }} close={close} />;
  }
  if (/^\/history(?:\s|$)/.test(command) && isHistoryPage(reply)) {
    return (
      <SessionHistoryPanel
        session={session}
        command={command}
        initial={reply}
        close={close}
        run={run}
        error={error}
        pending={pending}
      />
    );
  }
  if (command.trim() === "/workflows" && reply.workflows && !reply.panel) {
    return <SessionWorkflowsPanel session={session} initial={reply} close={close} />;
  }
  return (
    <Dialog
      open
      onOpenChange={(shown) => {
        if (!shown) close();
      }}
    >
      <DialogPopup ref={dialog} className="w-[42rem] max-w-[94vw]">
        <DialogHeader
          title={reply.panel?.title || reply.panel?.plugin || command.split(/\s/)[0]}
          description={reply.panel?.hint || undefined}
        />
        <DialogBody>
          <div
            ref={controls}
            tabIndex={-1}
            aria-label={confirmed ? "Confirm worktree removal" : undefined}
            className="flex max-h-[72vh] flex-col gap-3 text-sm"
          >
            {copied && (
              <p role="status" className="break-words">
                {command === "/copy" ? "Copied last agent message to clipboard." : "Copied " + reply.copy}
              </p>
            )}
            {tasks && <SessionTasks reply={reply} run={run} pending={pending} />}
            {reply.text && !copied && !tasks && (
              <pre
                tabIndex={0}
                className="min-h-8 shrink overflow-auto font-mono text-xs leading-5 break-words whitespace-pre-wrap select-text"
              >
                {reply.text}
              </pre>
            )}
            {!tasks && allChoices.length > 8 && (
              <SearchField
                label="Filter choices"
                hideLabel
                placeholder="Filter choices"
                value={query}
                onValueChange={(q) => {
                  filter(q);
                  ref.current?.scrollTo(0, 0);
                }}
              />
            )}
            {!tasks && allChoices.length > 0 && (
              <div
                ref={ref}
                className="relative max-h-[36vh] min-h-10 shrink-0 overflow-auto"
                role="list"
                aria-label="Choices"
              >
                <div className="relative" style={{ height: virtual.getTotalSize() }}>
                  {virtual.getVirtualItems().map((item) => {
                    const choice = choices[item.index];
                    return (
                      <div
                        key={item.key}
                        data-index={item.index}
                        role="listitem"
                        ref={virtual.measureElement}
                        className="absolute inset-x-0 top-0 flex items-center"
                        style={{ transform: "translateY(" + item.start + "px)" }}
                      >
                        <button
                          disabled={pending}
                          className="min-w-0 flex-1 rounded-md p-2 text-start break-words hover:bg-surface-muted focus-visible:bg-surface-muted"
                          onClick={() => run(choice.command)}
                        >
                          {choice.label}
                          {labels.get(choice.command) && (
                            <span className="ms-2 text-secondary">{labels.get(choice.command)}</span>
                          )}
                          {"detail" in choice && typeof choice.detail === "string" && choice.detail && (
                            <span className="ms-2 text-secondary">{choice.detail}</span>
                          )}
                        </button>
                        {"remove" in choice && choice.remove && command === "/worktree" && (
                          <Button
                            variant="ghost"
                            size="sm"
                            disabled={pending}
                            aria-label={"Remove " + choice.label}
                            title="Remove worktree (D)"
                            onClick={() => {
                              if (choice.remove) run(choice.remove);
                            }}
                          >
                            Remove
                          </Button>
                        )}
                      </div>
                    );
                  })}
                  {choices.length === 0 && <span className="text-secondary">No matching choices.</span>}
                </div>
              </div>
            )}
            {pending && <p role="status">Waiting for Agent…</p>}
            {(error || copyState === "failed") && (
              <p role="alert" className="text-danger">
                {error || "Could not write to the clipboard. Allow clipboard access and try again."}
              </p>
            )}
            <div className="flex justify-end gap-2">
              <Button
                size="sm"
                variant="secondary"
                disabled={pending || copyState === "copying"}
                onClick={() => void copy()}
              >
                {copyState === "failed"
                  ? "Retry copy"
                  : copyState === "copied"
                    ? "Copied"
                    : copyState === "copying"
                      ? "Copying…"
                      : "Copy"}
              </Button>
              <Button size="sm" onClick={close}>
                Done
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
