import { Button } from "@rokartur/ui/button";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "./internationalization";
import { GroupNote, ToolRow, ToolSection } from "./tool-settings-layout";

type Approval = { account: string; server: string; tool: string };

/** The tools of Agent's own MCP servers this project always allows Codex to run. */
export function CodexToolApprovals({ project }: { project: string }) {
  const t = useTranslation();
  const client = useQueryClient();
  const queryKey = ["tool-settings", project, "codex-tools"];
  const approvals = (revoke: Approval[]) => invoke<Approval[]>("codex_mcp_tool_approvals", { project, revoke });
  const list = useQuery({ queryKey, queryFn: () => approvals([]), staleTime: 0, retry: false });
  const change = useMutation({
    mutationFn: approvals,
    onSuccess: (left) => client.setQueryData(queryKey, left),
    retry: false,
  });
  const error = change.error ?? list.error;
  const saved = list.data ?? [];
  if (!error && saved.length === 0) return null;
  return (
    <ToolSection
      id="tools-codex-approvals"
      title={t("Agent tools")}
      description={t("{count} always allowed", { count: saved.length })}
      action={
        saved.length > 0 && (
          <Button size="sm" variant="ghost" disabled={change.isPending} onClick={() => change.mutate(saved)}>
            {t("Reset all")}
          </Button>
        )
      }
    >
      {error && <GroupNote tone="warning">{String(error)}</GroupNote>}
      {saved.map((approval) => (
        <ToolRow
          key={JSON.stringify(approval)}
          title={approval.tool}
          description={`${approval.server} · ${approval.account || t("Default Codex account")}`}
          control={
            <Button
              size="sm"
              disabled={change.isPending}
              aria-label={t("Revoke approval for {tool}", { tool: approval.tool })}
              onClick={() => change.mutate([approval])}
            >
              {t("Revoke approval")}
            </Button>
          }
        />
      ))}
    </ToolSection>
  );
}
