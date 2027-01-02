import { Button } from "@rokartur/ui/button";
import { Dialog, DialogHeader, DialogBody, DialogPopup } from "@rokartur/ui/dialog";
import { SearchField } from "@rokartur/ui/search-field";
import { useHotkey } from "@tanstack/react-hotkeys";
import { useVirtualizer } from "@tanstack/react-virtual";
import { type KeyboardEvent, useLayoutEffect, useRef, useState } from "react";
import type { SessionReply } from "./ipc";
import { PanelText } from "./panel-text";
import { composing } from "./keys";
import { accountLabels, useSessionPlugins } from "./plugin-status";
import { cliAccounts } from "./providers";
import { notify } from "./add-project-toasts";
import { useTranslation } from "./internationalization";
import { SessionAccounts } from "./session-accounts";
import { SessionModels } from "./session-models";
import { SessionEffort } from "./session-effort";
import { SessionGitPanel } from "./session-git";
import { isHistoryPage, SessionHistoryPanel } from "./session-history";
import { SessionWorkflowsPanel } from "./session-workflows";
import { SessionSettings, settingsReady } from "./session-settings";
import { planReady, SessionPlan } from "./session-plan";
import { PluginSetting, pluginField } from "./session-plugin-setting";
import { SessionTasks } from "./session-tasks";

/** Private command replies never become conversation messages. */
export function SessionReplyDialog({
  session,
  command,
  taskScope,
  reply,
  run,
  pending,
  error,
  close,
}: {
  session: string;
  command: string;
  taskScope?: string;
  reply: SessionReply & { localCopy?: "copied" | "failed" };
  run: (text: string) => void;
  pending: boolean;
  error: string;
  close: () => void;
}) {
  const t = useTranslation();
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
  const skills = !reply.panel && /^\/skills(?: |$)/.test(command);
  const servers = !reply.panel && /^\/mcp(?: |$)/.test(command) && !command.startsWith("/mcp import ");
  const repositories = new Map<string, string>();
  if (skills)
    for (const row of reply.choices) {
      if (row.command.startsWith("/skills repo "))
        repositories.set(row.command.slice("/skills repo ".length), row.label);
    }
  const skillName = (cmd: string) => /^\/skills (?:enable|disable) (.+)$/.exec(cmd)?.[1] ?? "";
  const allChoices =
    reply.panel?.rows ??
    (skills ? reply.choices.filter((row) => !row.command.startsWith("/skills repo ")) : reply.choices);
  const choices = allChoices.filter((choice) =>
    [
      choice.label,
      "detail" in choice ? choice.detail : "",
      labels.get(choice.command),
      repositories.get(skillName(choice.command)),
    ]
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
  // An import ticket belongs to this private reply. Never synthesize a
  // command or carry an earlier ticket over to the next selection.
  const ticket = reply.choices[0]?.command.match(/^\/mcp import (\d+) \d+$/)?.[1];
  const importing =
    !reply.panel &&
    command.startsWith("/mcp import ") &&
    ticket !== undefined &&
    reply.choices.every((row) => row.command.match(/^\/mcp import (\d+) (?:\d+|all|save|cancel)$/)?.[1] === ticket);
  // Older agents only offer individual levels and do not accept staged changes.
  const effortState = reply.text.match(/ · Ultracode: (on|off)$/)?.[1];
  const currentLevel = reply.choices.findIndex((row) => row.label.startsWith("✓ "));
  const effort =
    !reply.panel &&
    /^\/(effort|thinking)$/.test(command.trim()) &&
    effortState !== undefined &&
    currentLevel >= 0 &&
    reply.choices.every((row) => /^\/effort [a-z]+$/.test(row.command));
  const candidates = importing ? choices.filter((row) => / \d+$/.test(row.command)) : [];
  const actions = importing ? reply.choices.filter((row) => !/ \d+$/.test(row.command)) : [];
  const previous = command.match(/^\/mcp import \d+ (\d+)$/)?.[1];
  const initial = Math.max(
    0,
    candidates.findIndex((row) => row.command.endsWith(" " + previous)),
  );
  const [active, select] = useState(initial);
  const picker = useRef<HTMLDivElement>(null);
  const confirming = command.startsWith("/worktree remove ");
  const confirmed = confirming && reply.choices.find((choice) => /^\/worktree confirm \d+$/.test(choice.command));
  const controls = useRef<HTMLDivElement>(null);
  const dialog = useRef<HTMLDivElement>(null);
  const [warning, warn] = useState("");
  const pre = useRef<HTMLPreElement>(null);
  const changes = useRef<string[]>([]);
  const shellActions = useRef<string[]>([]);
  const shell =
    !reply.panel && command.startsWith("/tasks show shell ") && reply.choices.some((c) => c.command === "/tasks");
  const selected = useRef(0);
  const todo = !reply.panel && /^\/todos(?: |$)/.test(command);
  const diff = !reply.panel && command.startsWith("/changes ") && reply.choices.some((c) => c.command === "/changes");
  const pluginList = !reply.panel && /^\/plugins(?: |$)/.test(command);
  const removal =
    pluginList &&
    command.startsWith("/plugins remove ") &&
    reply.choices.find((c) => /^\/plugins confirm \d+$/.test(c.command));
  const models = !reply.panel && command.split(/\s/)[0] === "/model" && !!reply.model_options?.length;
  const setting =
    !reply.panel &&
    reply.choices.some((row) => row.command.startsWith("/config set ")) &&
    reply.choices.at(-1)?.command === "/settings";
  const navigable =
    !reply.panel &&
    (skills || servers || setting || pluginList || todo || ["/worktree", "/changes", "/memory"].includes(command));
  const focusRow = (index: number) => {
    const row = () => ref.current?.querySelector<HTMLButtonElement>(`[data-index="${index}"] > button`);
    if (row()) row()?.focus();
    else {
      const from = document.activeElement;
      virtual.scrollToIndex(index, { align: "auto" });
      requestAnimationFrame(() => {
        // The frame can be late: a control the user went to meanwhile keeps the focus, and with it the next Enter.
        const now = document.activeElement;
        const moved =
          now !== from && now instanceof HTMLElement && now.tabIndex >= 0 && !!dialog.current?.contains(now);
        if (!moved) row()?.focus();
      });
    }
  };
  // Only use paths returned by the preceding list in this dialog. The CLI
  // checks that the file is still part of this session before serving a diff.
  useLayoutEffect(() => {
    if (pending) return;
    if (!reply.panel && reply.tasks?.length)
      shellActions.current = reply.choices.map((c) => c.command).filter((c) => /^\/tasks (show|stop) shell /.test(c));
    if (shell) {
      pre.current?.focus();
      if (pre.current) pre.current.scrollTop = pre.current.scrollHeight;
    } else if (diff) {
      selected.current = Math.max(0, changes.current.indexOf(command));
      pre.current?.scrollTo(0, 0);
      pre.current?.focus();
    } else if (navigable && choices.length) {
      if (command === "/changes")
        changes.current = choices.map((c) => c.command).filter((c) => c.startsWith("/changes "));
      focusRow(Math.min(selected.current, Math.max(0, choices.length - (todo ? 2 : 1))));
    }
  }, [reply, pending, command, diff, shell, navigable]);
  const handleKeys = (event: KeyboardEvent<HTMLDivElement>) => {
    if (
      /^\/memory(?: open |$)/.test(command) &&
      !pending &&
      !composing(event.nativeEvent) &&
      event.ctrlKey &&
      !event.altKey &&
      !event.metaKey &&
      !event.shiftKey &&
      ["e", "g"].includes(event.key.toLowerCase()) &&
      event.target instanceof Element &&
      ref.current?.contains(event.target)
    ) {
      // The CLI's keys for its editor. Only a document's row has one: a folder ends in its own name.
      const row = event.target.closest<HTMLElement>("[data-index]");
      const file = row && choices[Number(row.dataset.index)];
      event.preventDefault();
      event.stopPropagation();
      if (!event.repeat && file?.command.startsWith("/memory open ") && file.label.endsWith(".md")) run(file.command);
      return;
    }
    if (pending || composing(event.nativeEvent) || event.altKey || event.ctrlKey || event.metaKey || event.shiftKey)
      return;
    if ((diff || shell) && pre.current && event.target === pre.current) {
      const lines = ({ ArrowUp: -1, ArrowDown: 1, PageUp: -10, PageDown: 10 } as Record<string, number>)[event.key];
      if (lines) {
        event.preventDefault();
        pre.current.scrollBy(0, lines * parseFloat(getComputedStyle(pre.current).lineHeight));
        return;
      }
      if (event.key === "ArrowLeft" || event.key === "ArrowRight") {
        event.preventDefault();
        const rows = shell ? shellActions.current.filter((c) => c.startsWith("/tasks show ")) : changes.current;
        const index = rows.indexOf(command);
        const next = index >= 0 && rows[index + (event.key === "ArrowLeft" ? -1 : 1)];
        if (next && !event.repeat) run(next);
      } else if (shell && event.key === "x") {
        event.preventDefault();
        const stop = shellActions.current.find((c) => c === command.replace("/tasks show ", "/tasks stop "));
        if (stop && !event.repeat) run(stop);
      }
      return;
    }
    if (skills && event.target instanceof HTMLInputElement && ["ArrowDown", "Enter", " "].includes(event.key)) {
      event.preventDefault();
      if (event.key === "ArrowDown") {
        if (choices.length) focusRow(0);
        return;
      }
      const first = choices[0];
      if (!first || event.repeat) return;
      const name = skillName(first.command);
      if (event.key === " " && name) run(first.command);
      if (event.key === "Enter" && repositories.has(name)) run("/skills repo " + name);
      return;
    }
    if (!navigable || !(event.target instanceof Element) || !ref.current?.contains(event.target)) return;
    const row = event.target.closest<HTMLElement>("[data-index]");
    if (!row) return;
    const index = Number(row.dataset.index);
    const choice = choices[index];
    if (!choice) return;
    if (skills && skillName(choice.command)) {
      const name = skillName(choice.command);
      if (event.key === "Enter" || event.key === " ") {
        event.preventDefault();
        if (event.repeat) return;
        if (event.key === " ") run(choice.command);
        else if (repositories.has(name)) run("/skills repo " + name);
        else warn(t("This skill has no source repository."));
        return;
      }
      if (event.key.length === 1) {
        event.preventDefault();
        filter(query + event.key);
        controls.current?.querySelector("input")?.focus();
        return;
      }
    }
    if (servers) {
      const server = /^\/mcp (?:enable|disable|reconnect|login|review) (.+)$/.exec(choice.command)?.[1];
      if (server && ["r", "l", " "].includes(event.key)) {
        event.preventDefault();
        const actions =
          event.key === "r" ? ["reconnect"] : event.key === "l" ? ["login"] : ["enable", "disable", "review"];
        const requested = reply.choices.find((c) => actions.some((a) => c.command === "/mcp " + a + " " + server));
        if (requested && !event.repeat) run(requested.command);
        return;
      }
    }
    if (pluginList) {
      const match = /^\/plugins (enable|disable|install|update|remove|settings) (.+)$/.exec(choice.command);
      if (match && ["d", "u", " ", "Enter"].includes(event.key)) {
        const action =
          event.key === "d"
            ? "remove"
            : event.key === "u"
              ? "update"
              : event.key === " "
                ? "enable|disable|install"
                : "settings";
        const target = reply.choices.find((c) =>
          action.split("|").some((a) => c.command === "/plugins " + a + " " + match[2]),
        );
        // Enter on a labelled action still invokes that action. On the
        // main enable/disable row it opens the installed plugin's settings.
        if (event.key === "Enter" && !["enable", "disable"].includes(match[1])) return;
        event.preventDefault();
        if (target && !event.repeat) run(target.command);
        return;
      }
    }
    if (setting && (event.key === "Home" || event.key === "End")) {
      event.preventDefault();
      focusRow(
        event.key === "Home" ? 0 : Math.max(0, choices.length - (choices.at(-1)?.command === "/settings" ? 2 : 1)),
      );
      return;
    }
    if (event.key === "ArrowDown" || event.key === "ArrowUp") {
      event.preventDefault();
      const direction = event.key === "ArrowDown" ? 1 : -1;
      let next = index + direction;
      while (todo && choices[next]?.command.startsWith("/todos delete ")) next += direction;
      if (choices[next]) focusRow(next);
    } else if (todo && (event.key === " " || event.key === "d")) {
      event.preventDefault();
      const id = /^\/todos (?:cycle|delete) (\d+)$/.exec(choice.command)?.[1];
      const target =
        id && choices.find((c) => c.command === "/todos " + (event.key === " " ? "cycle " : "delete ") + id);
      if (target && !event.repeat) run(target.command);
    } else if (
      command === "/worktree" &&
      event.key === "Enter" &&
      choice.label.startsWith("✓ ") &&
      choice.command.startsWith("/worktree select ")
    ) {
      event.preventDefault();
      if (!event.repeat) close();
    }
  };
  // The selected row is unmounted when the server replaces the list with a
  // confirmation. Keep focus in this private dialog, away from the prompt.
  useLayoutEffect(() => {
    if (confirmed && !pending) controls.current?.focus({ preventScroll: true });
  }, [confirmed, pending]);
  // Only a reviewed import can be accepted here. The CLI binds its ticket to this
  // session and checks that neither document has changed since the review.
  const importApproval =
    !reply.panel && /^\/memory review \d+ \d+$/.test(command)
      ? reply.choices.find((choice) => /^\/memory confirm \d+$/.test(choice.command))
      : undefined;
  useHotkey(
    "A",
    (event) => {
      if (importApproval && !event.repeat && !event.isComposing) run(importApproval.command);
    },
    { target: dialog, enabled: !pending && !!importApproval, ignoreInputs: true, requireReset: true },
  );
  useHotkey(
    "D",
    (event) => {
      if (event.repeat || event.isComposing) return;
      const accepted = confirmed || removal;
      if (accepted) {
        run(accepted.command);
        return;
      }
      const row = event.target instanceof Element ? event.target.closest<HTMLElement>("[data-index]") : null;
      if (!row || !ref.current?.contains(row)) return;
      const choice = choices[Number(row.dataset.index)];
      if (choice && "remove" in choice && choice.remove) run(choice.remove);
      else if (choice?.command.startsWith("/worktree select ")) {
        const first = choice === allChoices[0];
        warn(
          first
            ? t("The main worktree cannot be removed.")
            : choice.label.startsWith("✓ ")
              ? t("This thread runs in that worktree; move it first.")
              : choice.label.endsWith(" · branch, switch here")
                ? t("Only a worktree is removed here; the branch stays.")
                : t("This worktree cannot be removed."),
        );
      }
    },
    {
      target: dialog,
      enabled: !pending && (command === "/worktree" || !!confirmed || !!removal),
      ignoreInputs: true,
      requireReset: true,
    },
  );
  const trust =
    command.trim() === "/trust" && reply.choices.find((choice) => choice.command.startsWith("/trust confirm "));
  const opened = useRef(0);
  useLayoutEffect(() => {
    opened.current = performance.now();
  }, [trust && trust.command]);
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
  const field = pluginList && pluginField(command, reply.draft);
  if (field) return <PluginSetting key={command} field={field} run={run} pending={pending} error={error} />;
  if (settingsReady(command, reply))
    return <SessionSettings session={session} reply={reply} run={run} error={error} pending={pending} close={close} />;
  if (planReady(command, reply))
    return <SessionPlan session={session} reply={reply} run={run} error={error} pending={pending} close={close} />;
  if (command.trim() === "/account" && !reply.panel && cliAccounts(reply).length) {
    return (
      <SessionAccounts
        session={session}
        reply={reply}
        labels={labels}
        pending={pending}
        run={run}
        error={error}
        close={close}
      />
    );
  }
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
      onOpenChange={(shown, details) => {
        if (shown) return;
        if (setting && details.reason === "escape-key" && command.startsWith("/config show ")) {
          if (!pending && !details.event?.repeat) run("/settings");
          return;
        }
        if ((diff || shell) && details.reason === "escape-key") {
          if (!pending && !details.event?.repeat) run(shell ? "/tasks" : "/changes");
          return;
        }
        close();
      }}
    >
      <DialogPopup
        size="xl"
        ref={dialog}
        // Return in the filter field must not save the import.
        data-no-default={importing || effort || undefined}
        onKeyDownCapture={(event) => {
          if (
            command === "/hotkeys" &&
            !reply.panel &&
            event.key === "?" &&
            !event.altKey &&
            !event.ctrlKey &&
            !event.metaKey &&
            !composing(event.nativeEvent)
          ) {
            event.preventDefault();
            event.stopPropagation();
            if (!event.repeat) close();
            return;
          }
          if (
            !trust ||
            pending ||
            composing(event.nativeEvent) ||
            ["Shift", "Control", "Meta", "Alt", "Tab"].includes(event.key)
          )
            return;
          if (
            (event.key === "Enter" || event.key === " ") &&
            event.target instanceof Element &&
            event.target.closest("button")
          ) {
            if (event.target.closest("[data-index]") && (event.repeat || performance.now() - opened.current < 400))
              event.preventDefault();
            return;
          }
          event.preventDefault();
          event.stopPropagation();
          if (event.repeat || performance.now() - opened.current < 400) return;
          if (
            !event.altKey &&
            !event.ctrlKey &&
            !event.metaKey &&
            (event.key === "Enter" || event.key.toLowerCase() === "y")
          )
            run(trust.command);
          else {
            close();
            notify({ type: "warning", title: t("Project files stay unloaded for now. /trust loads them.") });
          }
        }}
        initialFocus={
          trust
            ? () => controls.current
            : models
              ? () => controls.current?.querySelector<HTMLInputElement>("input") ?? null
              : effort
                ? () =>
                    controls.current?.querySelector<HTMLButtonElement>('[role="radio"][aria-checked="true"]') ?? null
                : importing
                  ? () => picker.current?.querySelector<HTMLButtonElement>('[tabindex="0"]') ?? null
                  : navigable
                    ? () => ref.current?.querySelector<HTMLButtonElement>("[data-index] > button") ?? controls.current
                    : undefined
        }
      >
        <DialogHeader
          title={reply.panel?.title || reply.panel?.plugin || command.split(/\s/)[0]}
          description={reply.panel?.hint || undefined}
        />
        <DialogBody>
          <div
            ref={controls}
            onKeyDown={handleKeys}
            tabIndex={-1}
            aria-label={confirmed ? t("Confirm worktree removal") : undefined}
            className="flex max-h-[72vh] flex-col gap-3 text-sm"
          >
            {copied && (
              <p role="status" className="break-words">
                {command === "/copy"
                  ? t("Copied last agent message to clipboard.")
                  : t("Copied {text}", { text: reply.copy ?? "" })}
              </p>
            )}
            {tasks && <SessionTasks initialScope={taskScope} reply={reply} run={run} pending={pending} />}
            {reply.text && !copied && !tasks && !(models && !reply.choices.length) && (
              <pre
                ref={pre}
                tabIndex={0}
                className="min-h-8 shrink overflow-auto font-mono text-xs leading-5 break-words whitespace-pre-wrap select-text"
              >
                {diff || shell ? reply.text : <PanelText session={session} text={reply.text} />}
              </pre>
            )}
            {effort && (
              <SessionEffort
                levels={reply.choices.map((row) => row.command.slice("/effort ".length))}
                current={currentLevel}
                enabled={effortState === "on"}
                pending={pending}
                run={run}
              />
            )}
            {!!models && (
              <SessionModels
                initialQuery={command.slice(6).trim()}
                session={session}
                reply={reply}
                run={run}
                pending={pending}
              />
            )}
            {!models && !tasks && !effort && (skills || allChoices.length > 8) && (
              <SearchField
                label={t("Filter choices")}
                hideLabel
                placeholder={t("Filter choices")}
                value={query}
                onValueChange={(q) => {
                  filter(q);
                  select(0);
                  ref.current?.scrollTo(0, 0);
                }}
              />
            )}
            {importing && (
              <>
                <div ref={picker} role="group" aria-label={t("MCP servers")} className="max-h-[36vh] overflow-auto">
                  {candidates.map((row, index) => (
                    <button
                      key={row.command}
                      tabIndex={active === index ? 0 : -1}
                      aria-pressed={row.label.startsWith("[x]")}
                      disabled={pending}
                      className="block w-full rounded-md p-2 text-start break-words [--focus-outline-offset:-2px] hover:bg-hover focus-visible:bg-selected active:bg-surface-pressed aria-pressed:bg-selected"
                      onClick={() => run(row.command)}
                      onKeyDown={(event) => {
                        if (event.altKey || event.ctrlKey || event.metaKey || composing(event.nativeEvent)) return;
                        const key = event.key.toLowerCase();
                        if (key === "arrowup" || key === "arrowdown") {
                          event.preventDefault();
                          const next = Math.max(
                            0,
                            Math.min(candidates.length - 1, index + (key === "arrowdown" ? 1 : -1)),
                          );
                          select(next);
                          picker.current?.querySelectorAll("button")[next]?.focus();
                        } else if (key === "a" || key === "enter") {
                          event.preventDefault();
                          const action = actions.find((item) => item.command.endsWith(key === "a" ? " all" : " save"));
                          if (action && !event.repeat) run(action.command);
                        }
                      }}
                    >
                      {row.label}
                    </button>
                  ))}
                  {!candidates.length && <span className="text-secondary">{t("No matching servers.")}</span>}
                </div>
                <div className="flex flex-wrap gap-2">
                  {actions.map((row) => (
                    <Button
                      key={row.command}
                      size="sm"
                      variant={row.command.endsWith(" save") ? "primary" : "secondary"}
                      disabled={pending}
                      onClick={() => run(row.command)}
                    >
                      {row.label}
                    </Button>
                  ))}
                </div>
              </>
            )}
            {!models && !tasks && !effort && !importing && allChoices.length > 0 && (
              <div
                ref={ref}
                className="relative max-h-[36vh] min-h-10 shrink-0 overflow-auto"
                role="list"
                aria-label={t("Choices")}
              >
                <div className="relative" style={{ height: virtual.getTotalSize() }}>
                  {virtual.getVirtualItems().map((item) => {
                    const choice = choices[item.index];
                    return (
                      <div
                        key={item.key}
                        data-index={item.index}
                        role="listitem"
                        onFocus={() => {
                          if (navigable) {
                            selected.current = item.index;
                            warn("");
                          }
                        }}
                        ref={virtual.measureElement}
                        className="absolute inset-x-0 top-0 flex items-center"
                        style={{ transform: "translateY(" + item.start + "px)" }}
                      >
                        <button
                          disabled={pending}
                          className="min-w-0 flex-1 rounded-md p-2 text-start break-words [--focus-outline-offset:-2px] hover:bg-hover focus-visible:bg-selected active:bg-surface-pressed"
                          onClick={() => run(choice.command)}
                        >
                          {choice.label}
                          {skills && repositories.has(skillName(choice.command)) && (
                            <span className="ms-2 text-secondary">
                              Enter · {repositories.get(skillName(choice.command))}
                            </span>
                          )}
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
                            aria-label={t("Remove {label}", { label: choice.label })}
                            title={`${t("Remove worktree")} (D)`}
                            onClick={() => {
                              if (choice.remove) run(choice.remove);
                            }}
                          >
                            {t("Remove")}
                          </Button>
                        )}
                      </div>
                    );
                  })}
                  {choices.length === 0 && <span className="text-secondary">{t("No matching choices.")}</span>}
                </div>
              </div>
            )}
            {warning && <p role="status">{warning}</p>}
            {pending && <p role="status">{t("Waiting for Agent…")}</p>}
            {(error || copyState === "failed") && (
              <p role="alert" className="text-danger">
                {error || t("Could not write to the clipboard. Allow clipboard access and try again.")}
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
                  ? t("Retry copy")
                  : copyState === "copied"
                    ? t("Copied")
                    : copyState === "copying"
                      ? t("Copying…")
                      : t("Copy")}
              </Button>
              <Button size="sm" variant={importing || effort ? "secondary" : "primary"} onClick={close}>
                {t("Done")}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}
