import { Button } from "@rokartur/ui/button";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useTranslation } from "./internationalization";
import { GroupNote, ToolRow, ToolSection } from "./tool-settings-layout";

export function CodexVisualApprovals({ project }: { project: string }) {
  const t = useTranslation();
  const client = useQueryClient();
  const queryKey = ["tool-settings", project, "codex-visual"];
  const approvals = (revoke: string | null) => invoke<string[]>("codex_visual_approvals", { project, revoke });
  const list = useQuery({ queryKey, queryFn: () => approvals(null), staleTime: 0, retry: false });
  const change = useMutation({
    mutationFn: (account: string) => approvals(account),
    onSuccess: (accounts) => client.setQueryData(queryKey, accounts),
    retry: false,
  });
  return (
    <ToolSection
      id="tools-codex-visual"
      title={t("Codex project approvals")}
      description={t("Revoking approval makes Codex ask again the next time it displays HTML in this project.")}
    >
      {(list.isError || change.isError) && <GroupNote tone="warning">{String(change.error ?? list.error)}</GroupNote>}
      {list.data?.length === 0 && <GroupNote>{t("No saved HTML approvals for this project.")}</GroupNote>}
      {list.data?.map((account) => (
        <ToolRow
          key={account}
          title={t("Display HTML in chat")}
          description={account || t("Default Codex account")}
          control={
            <Button size="sm" variant="secondary" disabled={change.isPending} onClick={() => change.mutate(account)}>
              {t("Revoke approval")}
            </Button>
          }
        />
      ))}
    </ToolSection>
  );
}
