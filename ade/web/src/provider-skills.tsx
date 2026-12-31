import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { Button } from "@rokartur/ui/button";
import { Input } from "@rokartur/ui/input";
import { useState } from "react";
import { useTranslation } from "./internationalization";
import { ManagedBy } from "./managed-policy";
import { GroupNote, ToolRow, ToolSection } from "./tool-settings-layout";
import type { SkillScope } from "./skill-visibility";

type Rules = { environment: string[]; project: Record<string, boolean>; locked: boolean };
type Edit = { name: string; here: boolean; disabled: boolean | null };

export function ProviderSkills({ scope, project, names }: { scope?: SkillScope; project?: string; names: string[] }) {
  const t = useTranslation();
  const [typed, setTyped] = useState("");
  const client = useQueryClient();
  const path = project || null;
  const key = ["provider-skills", path];
  const request = (change: Edit | null) => invoke<Rules>("provider_skills", { project: path, change });
  const rules = useQuery({ queryKey: key, queryFn: () => request(null), enabled: !scope?.remote_host });
  const edit = useMutation({
    mutationFn: request,
    onSuccess: async (data, change) => {
      client.setQueryData(["provider-skills", path], data);
      if (change?.name === typed.trim()) setTyped("");
      await client.invalidateQueries({ queryKey: ["provider-skills"] });
    },
  });
  if (scope?.remote_host) return <GroupNote>Manage agent skills on the host that runs this session.</GroupNote>;
  const provider = scope?.command?.[0];
  const supported = provider && ["codex", "opencode", "claude-agent-acp"].includes(provider);
  const data = rules.data;
  const busy = edit.isPending || !data || data.locked;
  const all = new Set([...names, ...(data?.environment ?? []), ...Object.keys(data?.project ?? {})]);
  const search = typed.trim();
  const change = (name: string, here: boolean, disabled: boolean | null) => edit.mutate({ name, here, disabled });
  return (
    <ToolSection
      id="tools-provider-skills"
      title="Agent skill access"
      description="Hide skills by exact name in new Claude Code, Codex and OpenCode sessions. A project can override the device default."
    >
      {scope && !supported && (
        <GroupNote>The current agent does not support hiding individual skills through these controls.</GroupNote>
      )}
      {data?.locked && (
        <GroupNote>
          <ManagedBy />
        </GroupNote>
      )}
      {rules.isError && <p role="alert">Could not load agent skill access.</p>}
      {edit.isError && <p role="alert">{String(edit.error)}</p>}
      <ToolRow
        title="Skill name"
        control={
          <Button size="sm" disabled={busy || !search || all.has(search)} onClick={() => change(search, !!path, true)}>
            {t("Hide")} {path ? "in project" : "on device"}
          </Button>
        }
      >
        <Input label="Exact skill name" value={typed} onChange={(e) => setTyped(e.target.value)} />
      </ToolRow>
      {data &&
        [...all]
          .sort()
          .filter((name) => name.includes(search))
          .map((name) => {
            const global = data.environment.includes(name);
            const override = Object.hasOwn(data.project, name) ? data.project[name] : undefined;
            const hidden = override ?? global;
            return (
              <ToolRow
                key={name}
                title={name}
                label={"Agent skill " + name}
                description={hidden ? "Hidden from supported agents" : "Available to supported agents"}
                control={
                  <>
                    <Button size="sm" variant="ghost" disabled={busy} onClick={() => change(name, false, !global)}>
                      {global ? "Show" : t("Hide")} on device
                    </Button>
                    {path && (
                      <Button size="sm" variant="ghost" disabled={busy} onClick={() => change(name, true, !hidden)}>
                        {hidden ? "Show" : t("Hide")} in project
                      </Button>
                    )}
                    {path && override !== undefined && (
                      <Button size="sm" variant="ghost" disabled={busy} onClick={() => change(name, true, null)}>
                        Use device default
                      </Button>
                    )}
                  </>
                }
              />
            );
          })}
    </ToolSection>
  );
}
