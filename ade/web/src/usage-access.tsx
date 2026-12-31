// Usage access (T3 Code's "Show agent usage?"): which agents' own history Usage may read. The Agent CLI's journals and
// this window's sessions are Agent's data and are always shown. Claude Code and Codex keep history of their own on this
// computer, so Usage asks first, per agent, before Rust opens a single file of it. The answer is kept on this device and
// can be taken back at any time; Rust applies it on every read, so what this page does not ask, it cannot read.
import { AlertContent, AlertDescription, AlertIcon, AlertRoot, AlertTitle } from "@rokartur/ui/alert";
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { SkeletonPlaceholder } from "@rokartur/ui/skeleton";
import { Switch } from "@rokartur/ui/switch";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { ToolbarGlyph } from "./icon";
import { useTranslation } from "./internationalization";
import { setUsageAccess, usageAccess, type UsageAgent } from "./usage-ipc";
import { ProviderMark } from "./usage-mark";
import { accessChoices, accessFailure, unansweredAgents, type AccessAgent } from "./usage-model";

export const ACCESS_KEY = ["usage-access"] as const;

/**
 * The saved answers and the way to change them. Every change throws away what the page had read, because an agent
 * that was just turned off must leave the screen and memory with its answer, and one just turned on must be read.
 */
export function useUsageAccess() {
  const client = useQueryClient();
  const query = useQuery({
    queryKey: ACCESS_KEY,
    queryFn: usageAccess,
    // Another window may have answered.
    refetchOnWindowFocus: true,
    staleTime: 5_000,
  });
  const save = useMutation({
    mutationFn: (choices: { agent: UsageAgent; allowed: boolean }[]) => setUsageAccess(choices),
    onSuccess: (access) => {
      client.setQueryData(ACCESS_KEY, access);
      void client.resetQueries({ queryKey: ["usage"] });
      void client.resetQueries({ queryKey: ["usage-limits"] });
    },
  });
  return { query, save, access: query.data };
}

function Rows({
  agents,
  isOn,
  disabled,
  onToggle,
}: {
  agents: readonly AccessAgent[];
  isOn: (agent: AccessAgent) => boolean;
  disabled: boolean;
  onToggle: (agent: AccessAgent, on: boolean) => void;
}) {
  return (
    <ul className="divide-y divide-border overflow-hidden rounded-xl border border-border bg-surface">
      {agents.map((agent) => (
        <li key={agent.agent} className="flex items-center gap-3 px-3.5 py-3">
          <ProviderMark provider={agent.agent} className="size-4 shrink-0" />
          <div className="flex min-w-0 flex-1 flex-col gap-0.5">
            <span className="truncate text-sm font-medium">{agent.label}</span>
            <span className="text-xs text-secondary">{agent.reads}</span>
          </div>
          <Switch
            label=""
            aria-label={agent.label}
            checked={isOn(agent)}
            disabled={disabled}
            onCheckedChange={(checked) => onToggle(agent, Boolean(checked))}
          />
        </li>
      ))}
    </ul>
  );
}

/** What the saved answers' file says about itself when it cannot be used as it is. */
export function AccessNotice({ text }: { text: string }) {
  return (
    <AlertRoot tone="warning" role="status">
      <AlertIcon />
      <AlertContent>
        <AlertDescription>{text}</AlertDescription>
      </AlertContent>
    </AlertRoot>
  );
}

function SaveFailure({ error, onRetry }: { error: unknown; onRetry: () => void }) {
  const t = useTranslation();
  return (
    <AlertRoot tone="danger" role="alert">
      <AlertIcon />
      <AlertContent>
        <AlertTitle>Usage access was not saved</AlertTitle>
        <AlertDescription>{accessFailure(error)}</AlertDescription>
      </AlertContent>
      <Button variant="secondary" size="sm" onClick={onRetry}>
        {t("Try again")}
      </Button>
    </AlertRoot>
  );
}

/**
 * The question the page shows in place of its content until every agent listed has an answer. The rest of Agent
 * stays usable, and closing the page without answering asks again next time.
 */
export function UsageAccessQuestion({
  agents,
  notice,
  saving,
  error,
  onAnswer,
}: {
  agents: readonly AccessAgent[];
  /** Why the earlier answers cannot be used, when they cannot. */
  notice?: string | null;
  saving: boolean;
  error: unknown;
  onAnswer: (choices: { agent: UsageAgent; allowed: boolean }[]) => void;
}) {
  const t = useTranslation();
  const [declined, setDeclined] = useState<ReadonlySet<UsageAgent>>(() => new Set());
  const none = agents.every((agent) => declined.has(agent.agent));
  const answer = (allowSelected: boolean) => onAnswer(accessChoices(agents, declined, allowSelected));
  return (
    <section
      aria-labelledby="usage-access-title"
      className="mx-auto flex min-h-[min(34rem,70vh)] w-full max-w-sm flex-col justify-center gap-5"
    >
      <div className="flex flex-col gap-1">
        <h2 id="usage-access-title" className="text-xl leading-snug font-semibold">
          Show agent usage?
        </h2>
        <p className="text-sm text-secondary">
          Agent reads these from each agent&apos;s own history on this computer, never from its sign-in. Pick which
          agents to allow. You can change this later.
        </p>
      </div>
      <Rows
        agents={agents}
        isOn={(agent) => !declined.has(agent.agent)}
        disabled={saving}
        onToggle={(agent, on) =>
          setDeclined((current) => {
            const next = new Set(current);
            if (on) next.delete(agent.agent);
            else next.add(agent.agent);
            return next;
          })
        }
      />
      {notice ? <AccessNotice text={notice} /> : null}
      {error ? <SaveFailure error={error} onRetry={() => answer(true)} /> : null}
      <div className="flex justify-end gap-2">
        <Button variant="secondary" disabled={saving} onClick={() => answer(false)}>
          Don&apos;t allow
        </Button>
        <Button disabled={saving || none} loading={saving} onClick={() => answer(true)}>
          {t("Allow")}
        </Button>
      </div>
    </section>
  );
}

/**
 * The current answers as switches, for the dialog on the Usage page and for a settings page that wants them. A switch
 * saves at once, so turning an agent off is one click and it takes effect on the next read.
 */
export function UsageAccessPanel() {
  const t = useTranslation();
  const { query, save, access } = useUsageAccess();
  if (query.isPending) return <SkeletonPlaceholder lines={2} label="Loading usage access" />;
  if (!access) {
    return (
      <AlertRoot tone="danger" role="alert">
        <AlertIcon />
        <AlertContent>
          <AlertTitle>Usage access could not be read</AlertTitle>
          <AlertDescription>{accessFailure(query.error)}</AlertDescription>
        </AlertContent>
        <Button variant="secondary" size="sm" onClick={() => void query.refetch()}>
          {t("Try again")}
        </Button>
      </AlertRoot>
    );
  }
  const pending = save.isPending ? save.variables : undefined;
  const isOn = (agent: AccessAgent) => {
    const choice = pending?.find((one) => one.agent === agent.agent);
    return choice ? choice.allowed : agent.state === "allowed";
  };
  return (
    <div className="flex flex-col gap-3">
      <p className="text-xs text-secondary">
        The Agent CLI&apos;s journals and the sessions run here are always counted. These agents keep history of their
        own on this computer, and Agent opens it only while a switch is on. Nothing is sent anywhere, and sign-ins are
        never read.
      </p>
      {access.notice ? <AccessNotice text={access.notice} /> : null}
      <Rows
        agents={access.agents}
        isOn={isOn}
        disabled={save.isPending || access.locked}
        onToggle={(agent, on) => save.mutate([{ agent: agent.agent, allowed: on }])}
      />
      {save.isError ? (
        <SaveFailure error={save.error} onRetry={() => save.variables && save.mutate(save.variables)} />
      ) : null}
      {unansweredAgents(access).length > 0 ? (
        <p className="text-xs text-secondary">An agent that was never answered is treated as off.</p>
      ) : null}
    </div>
  );
}

/** The panel in a dialog, opened from the page's header. */
export function UsageAccessDialog({ onClose }: { onClose: () => void }) {
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="w-[min(96vw,30rem)]">
        <DialogHeader
          title="Usage access"
          description="Which agents' own history Usage may read. Turn one off to stop reading it."
        />
        <DialogBody>
          <UsageAccessPanel />
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

export function AccessButton({ onClick }: { onClick: () => void }) {
  return (
    <Button variant="secondary" size="sm" onClick={onClick} aria-label="Usage access" title="Usage access">
      <span className="flex items-center gap-1.5">
        <ToolbarGlyph name="shield" />
        <span className="hidden @2xl:inline">Access</span>
      </span>
    </Button>
  );
}
