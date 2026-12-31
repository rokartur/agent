import { useQuery } from "@tanstack/react-query";
import { useMemo } from "react";
import { environmentsView } from "./environment-ipc";
import { projects, type ConfigOption } from "./ipc";
import { ownerOf } from "./composer-models";
import type { MentionSources } from "./composer-menu-items";
import { useTranslation } from "./internationalization";

export function modelMentions(config: readonly ConfigOption[], program: string) {
  const provider = program
    .split(/[\\/]/u)
    .at(-1)
    ?.replace(/\.exe$/iu, "")
    .toLowerCase();
  const models = new Map<string, string>();
  for (const option of config) {
    if (option.category !== "model") continue;
    for (const choice of option.choices) {
      const instance = ownerOf(choice) ?? (provider === "opencode" ? "opencode" : "");
      const slug =
        instance && choice.value.startsWith(instance + "/") ? choice.value.slice(instance.length + 1) : choice.value;
      const id = instance && !slug.includes(":") ? slug + ":" + instance : slug;
      if (id && !/[\s@]/u.test(id)) models.set(id, choice.name || choice.value);
    }
  }
  return Array.from(models, ([id, label]) => ({ id, label }));
}

export function useMentionSources(
  text: string,
  config: ConfigOption[],
  program: string,
  provided?: Omit<MentionSources, "files">,
) {
  const t = useTranslation();
  const at = text.includes("@");
  const folders = useQuery({
    queryKey: ["projects"],
    queryFn: projects,
    enabled: !provided?.projects && (at || /[\\/]/u.test(text)),
    staleTime: 30000,
  });
  const devices = useQuery({
    queryKey: ["environments"],
    queryFn: environmentsView,
    enabled: !provided?.environments && at,
    staleTime: 30000,
  });
  return useMemo(
    () => ({
      ...provided,
      projects: provided?.projects ?? folders.data,
      models: provided?.models ?? modelMentions(config, program),
      environments:
        provided?.environments ??
        (devices.data
          ? [
              { id: "local", label: devices.data.local.name || t("This computer"), online: true },
              ...devices.data.hosts.map((host) => ({
                id: host.id.replaceAll("@", "%40"),
                label: host.label,
                online: host.online || host.listener.kind === "up",
              })),
            ]
          : undefined),
    }),
    [provided, folders.data, devices.data, config, program, t],
  );
}
