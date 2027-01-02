// Where a scheduled task's threads run: this computer, or another one that is online. Adapted from T3 Code,
// apps/web/src/components/settings/ScheduledTasksSettings.tsx at 3f4e5a218213c8885d9fe10f2c4478829385e5fc.
// Copyright (c) 2026 T3 Tools Inc. MIT license in public/licenses/t3-code-MIT.txt.
import {
  SelectControl,
  SelectIcon,
  SelectItem,
  SelectList,
  SelectPopup,
  SelectRoot,
  SelectTrigger,
  SelectValue,
} from "@rokartur/ui/select";
import { useMutation, useQuery } from "@tanstack/react-query";
import { errorText, hostOf } from "./automations-model";
import { EnvironmentIcon } from "./environment-icons";
import { environmentLaunch, environmentsView, LOCAL } from "./environment-ipc";
import { startable } from "./environment-model";
import { ENVIRONMENTS_QUERY } from "./environment-page";
import { useTranslation } from "./internationalization";

export function RunsOnSelect({ command, onPick }: { command: string[]; onPick: (command: string[]) => void }) {
  const t = useTranslation();
  const view = useQuery({ queryKey: ENVIRONMENTS_QUERY, queryFn: environmentsView }).data;
  const launch = useMutation({ mutationFn: environmentLaunch, onSuccess: onPick });
  const host = hostOf(command);
  const environments = [
    { value: LOCAL, label: t("This computer"), icon: "", disabled: view?.remote_only },
    ...(view ? startable(view) : []).map(({ name, label, icon, online }) => ({
      value: name!,
      label,
      icon,
      disabled: !online,
    })),
  ];
  if (!environments.some(({ value }) => value === host))
    environments.push({ value: host, label: host, icon: "", disabled: true });
  const labelled = (value: string) => {
    const { icon, label } = environments.find((one) => one.value === value)!;
    return (
      <span className="flex min-w-0 items-center gap-2">
        <EnvironmentIcon name={icon} fallback={value === LOCAL ? "laptop" : "desktop"} className="size-4 shrink-0" />
        <span className="truncate">{label}</span>
      </span>
    );
  };
  return (
    <>
      <SelectRoot
        label={t("Runs on")}
        options={environments}
        value={launch.isPending ? launch.variables : host}
        onValueChange={(next) => next !== host && launch.mutate(next)}
      >
        <SelectControl disabled={launch.isPending}>
          <SelectTrigger aria-label={t("Runs on")}>
            <SelectValue>{labelled(launch.isPending ? launch.variables : host)}</SelectValue>
            <SelectIcon />
          </SelectTrigger>
          <SelectPopup>
            <SelectList renderItem={(option) => <SelectItem option={option}>{labelled(option.value)}</SelectItem>} />
          </SelectPopup>
        </SelectControl>
      </SelectRoot>
      {launch.error && (
        <p role="alert" className="text-xs text-danger">
          {errorText(launch.error)}
        </p>
      )}
    </>
  );
}
