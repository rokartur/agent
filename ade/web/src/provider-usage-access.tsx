import { Switch } from "@rokartur/ui/switch";
import { useTranslation } from "./internationalization";
import { Group } from "./provider-section";
import { useUsageAccess } from "./usage-access";
import type { UsageAgent } from "./usage-ipc";
import { accessFailure } from "./usage-model";

const AGENTS: Record<string, UsageAgent | undefined> = {
  codex: "codex",
  claudeAgent: "claude",
  copilot: "copilot",
};

/** Whether the Usage page reads this provider's history: the answer Usage itself asks for. */
export function ProviderUsageAccess({ id, name }: { id: string; name: string }) {
  const agent = AGENTS[id];
  return agent && <Access agent={agent} name={name} />;
}

function Access({ agent, name }: { agent: UsageAgent; name: string }) {
  const t = useTranslation();
  const { access, save } = useUsageAccess();
  const row = access?.agents.find((each) => each.agent === agent);
  if (!access || !row) return null;
  return (
    <Group>
      <div className="flex min-h-12 items-center gap-3 px-3 py-2">
        <div className="min-w-0 flex-1">
          <p className="text-sm font-medium">{t("Show in Usage")}</p>
          <p className="text-xs text-secondary">{t(row.reads)}</p>
          {(save.error || access.notice) && (
            <p role="alert" className="text-xs text-danger">
              {save.error ? accessFailure(save.error) : access.notice}
            </p>
          )}
        </div>
        <Switch
          aria-label={t("Show {provider} in Usage", { provider: name })}
          checked={row.state === "allowed"}
          disabled={access.locked || save.isPending}
          onCheckedChange={(allowed) => save.mutate([{ agent, allowed: !!allowed }])}
        />
      </div>
    </Group>
  );
}
