// Settings → Labs: the switch workflows wait for, and while it is on how many skipped runs the list keeps.
import { Button } from "@rokartur/ui/button";
import { Switch } from "@rokartur/ui/switch";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { AUTOMATIONS_KEY, automationsView, setAutomationSettings } from "./automations-ipc";
import { errorText, MAX_SKIPPED_KEPT } from "./automations-model";
import { useAutomationEvents } from "./automations-tasks";
import { useTranslation } from "./internationalization";
import { SettingsRow } from "./settings-layout";
import { NumberField } from "./settings-rows";

export function WorkflowRows({ openWorkflows }: { openWorkflows?: () => void }) {
  const t = useTranslation();
  const client = useQueryClient();
  useAutomationEvents();
  const view = useQuery({ queryKey: [AUTOMATIONS_KEY, "view"], queryFn: automationsView });
  const save = useMutation({
    mutationFn: setAutomationSettings,
    onSettled: () => client.invalidateQueries({ queryKey: [AUTOMATIONS_KEY] }),
  });
  const settings = view.data?.settings;
  const problem = save.error ?? view.error;
  return (
    <>
      <SettingsRow
        id="workflows"
        title={t("Workflows")}
        description={t("Run workflows from this server's workflows folder via the command palette.")}
        status={problem ? <span role="alert">{errorText(problem)}</span> : undefined}
        control={
          <div className="flex items-center gap-2">
            {settings?.workflows && openWorkflows && (
              <Button variant="ghost" size="sm" onClick={openWorkflows}>
                {t("Open Workflows")}
              </Button>
            )}
            <Switch
              aria-label={t("Workflows")}
              checked={settings?.workflows ?? false}
              disabled={!settings}
              onCheckedChange={(on) => save.mutate({ workflows: !!on })}
            />
          </div>
        }
      />
      {settings?.workflows && (
        <SettingsRow
          id="workflow-skipped-runs"
          title={t("Skipped runs kept")}
          description={t(
            "A scheduled run that was missed by too long is listed as skipped. Older ones past this count are dropped.",
          )}
          control={
            <NumberField
              label={t("Skipped runs kept")}
              value={settings.skipped_runs_kept}
              min={0}
              max={MAX_SKIPPED_KEPT}
              onSave={(kept) => save.mutate({ skipped_runs_kept: kept })}
            />
          }
        />
      )}
    </>
  );
}
