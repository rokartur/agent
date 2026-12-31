// Skills and skill profiles in Settings → Tools, with Agent's rules: hiding a skill writes `disabled_skills`,
// a repo switch hides or shows every skill it brought, and a skill a profile holds loads only while that profile is on.
// Hiding a suggestion in the composer leaves the CLI and other environments alone.
import { ProviderSkills } from "./provider-skills";
import { useQuery } from "@tanstack/react-query";
import { sessionRecords } from "./ipc";
import { type SkillScope, setSkillHidden, useSkillVisibility } from "./skill-visibility";
import { Badge } from "@rokartur/ui/badge";
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { Input } from "@rokartur/ui/input";
import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { Switch } from "@rokartur/ui/switch";
import { useDeferredValue, useState } from "react";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { changeSkills, type ProfileRow, type SkillChange, type SkillRow } from "./tool-settings-ipc";
import { ConfirmDialog, GroupNote, Mono, StateBadge, ToolRow, ToolSection } from "./tool-settings-layout";
import { matchesSkill, skillState } from "./tool-settings-model";
import type { Act } from "./tool-settings-page";
import type { ToolSettingsView } from "./tool-settings-ipc";

type SkillsView = ToolSettingsView["skills"];

const PROFILE = /^[A-Za-z0-9_-]{1,40}$/;
const PRIORITY = [
  { value: "project", label: "Project wins" },
  { value: "global", label: "Global wins" },
];

export function ToolSkills({
  view,
  project,
  act,
  scope,
}: {
  view: SkillsView;
  project: string | undefined;
  act: Act;
  scope?: SkillScope;
}) {
  const [search, setSearch] = useState("");
  const query = useDeferredValue(search);
  const change = (what: string, next: SkillChange) => act(what, () => changeSkills(project ?? null, next));
  const shown = view.skills.filter((skill) => matchesSkill(skill, query));
  const active = view.profiles.filter((profile) => profile.active).map((profile) => profile.name);

  return (
    <>
      <ToolSection
        id="tools-skills"
        title="Skills"
        description={
          <>
            {view.skills.length} skill{view.skills.length === 1 ? "" : "s"} from <Mono>~/.agents/skills</Mono>
            {view.context_source !== ".agents" && (
              <>
                {" "}
                and <Mono>~/.claude/skills</Mono>
              </>
            )}
            {project && (view.project_loaded ? " and this project" : "; this project's skills load once you trust it")}.
            Hiding a skill hides it in every project.
            {active.length > 0 && <> Active profiles: {active.join(", ")}.</>}
          </>
        }
        action={
          <Input
            label="Search skills"
            hideLabel
            type="search"
            placeholder="Search skills"
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            className="w-56"
          />
        }
      >
        <ToolRow
          title="When a project skill has a global skill's name"
          description="Agent loads one of the two. This is its conflict_priority."
          control={
            <SegmentedControlRoot
              className="[--text-muted:var(--text-secondary)]"
              label="Skill name clashes"
              options={PRIORITY}
              value={view.conflict_priority}
              onValueChange={(value) => void change("Changing which skill wins", { kind: "conflict_priority", value })}
            >
              <SegmentedControlList />
            </SegmentedControlRoot>
          }
        />
        {view.repos.map((source) => {
          const skills = view.skills.filter((skill) => skill.source === source);
          const on = skills.some((skill) => !skill.disabled);
          return (
            <ToolRow
              key={`repo:${source}`}
              label={`Repo ${source}`}
              title={<Mono>{source}</Mono>}
              description={`${skills.length} skill${skills.length === 1 ? "" : "s"} installed with npx skills from this repo.`}
              control={
                <Switch
                  aria-label={`Skills from ${source}`}
                  checked={on}
                  onCheckedChange={() =>
                    void change(on ? "Hiding the repo's skills" : "Showing the repo's skills", {
                      kind: "toggle_repo",
                      source,
                    })
                  }
                />
              }
            />
          );
        })}
        {view.skills.length === 0 && (
          <GroupNote>No skills installed. Add some with npx skills add owner/repo.</GroupNote>
        )}
        {view.skills.length > 0 && shown.length === 0 && <GroupNote>No skill matches “{query}”.</GroupNote>}
        {shown.length > 0 && (
          <div role="list" aria-label="Skills">
            {shown.map((skill) => (
              <div role="listitem" key={skill.path}>
                <SkillItem
                  skill={skill}
                  onToggle={() =>
                    void change(skill.disabled ? "Showing the skill" : "Hiding the skill", {
                      kind: "toggle_skill",
                      name: skill.name,
                    })
                  }
                />
              </div>
            ))}
          </div>
        )}
      </ToolSection>
      <ProviderSkills scope={scope} project={project} names={shown.map((skill) => skill.name)} />
      <SkillSuggestions scope={scope} view={view} query={query} />
      <Profiles view={view} change={change} />
    </>
  );
}

function SkillItem({ skill, onToggle }: { skill: SkillRow; onToggle: () => void }) {
  const t = useTranslation();
  const state = skillState(skill);
  return (
    <ToolRow
      label={`Skill ${skill.name}`}
      title={
        <>
          {skill.name}
          <StateBadge {...state} />
          <Badge tone="neutral" size="sm">
            {skill.global ? "Global" : "Project"}
          </Badge>
          {!skill.model_invocable && (
            <Badge tone="neutral" size="sm" title="disable-model-invocation: true">
              Only by /skill:{skill.name}
            </Badge>
          )}
        </>
      }
      description={skill.description || t("No description.")}
      status={
        <span className="flex min-w-0 flex-col gap-0.5">
          <span className="tool-settings-target" title={skill.path}>
            {skill.path}
          </span>
          {skill.shadows && <span>Wins over the skill of the same name in {skill.shadows}.</span>}
          {skill.profiles.length > 0 && <span>In profiles: {skill.profiles.join(", ")}</span>}
        </span>
      }
      control={
        <Switch
          aria-label={t("Show {label}", { label: skill.name })}
          checked={!skill.disabled}
          onCheckedChange={onToggle}
        />
      }
    />
  );
}

function Profiles({
  view,
  change,
}: {
  view: SkillsView;
  change: (what: string, next: SkillChange) => Promise<boolean>;
}) {
  const t = useTranslation();
  const [name, setName] = useState("");
  const [problem, setProblem] = useState<string | null>(null);
  const [editing, setEditing] = useState<string | null>(null);
  const [renaming, setRenaming] = useState<string | null>(null);
  const [deleting, setDeleting] = useState<string | null>(null);
  const editingProfile = view.profiles.find((profile) => profile.name === editing);

  const create = async () => {
    const trimmed = name.trim();
    if (!PROFILE.test(trimmed)) return setProblem("Use up to 40 letters, digits, - and _.");
    if (view.profiles.some((profile) => profile.name === trimmed))
      return setProblem("A profile with this name exists.");
    setProblem(null);
    if (await change("Creating the profile", { kind: "create_profile", name: trimmed })) {
      setName("");
      setEditing(trimmed);
    }
  };

  return (
    <ToolSection
      id="tools-skill-profiles"
      title="Skill profiles"
      description="A profile is a set of skills and repos. A skill a profile holds loads only while one of its profiles is active; a skill no profile holds loads unless hidden."
    >
      <ToolRow
        title={t("New profile")}
        control={
          <form
            className="flex items-start gap-2"
            onSubmit={(event) => {
              event.preventDefault();
              void create();
            }}
          >
            <Input
              label="Profile name"
              hideLabel
              placeholder="frontend"
              value={name}
              error={problem ?? undefined}
              onChange={(event) => setName(event.target.value)}
              className="w-44"
            />
            <Button type="submit" variant="secondary" size="sm" disabled={!name.trim()}>
              <span className="flex items-center gap-1.5">
                <Icon name="plus" />
                Create
              </span>
            </Button>
          </form>
        }
      />
      {view.profiles.map((profile) => (
        <ToolRow
          key={profile.name}
          label={`Profile ${profile.name}`}
          title={
            <>
              {profile.name}
              {profile.active && <StateBadge label="Active" tone="info" />}
            </>
          }
          description={profile.entries.length ? profile.entries.join(", ") : "Empty: choose its skills."}
          control={
            <>
              <Button variant="ghost" size="sm" onClick={() => setEditing(profile.name)}>
                Choose skills…
              </Button>
              <Button variant="ghost" size="sm" onClick={() => setRenaming(profile.name)}>
                {t("Rename")}
              </Button>
              <Button variant="ghost" size="sm" onClick={() => setDeleting(profile.name)}>
                Delete
              </Button>
              <Switch
                aria-label={`Profile ${profile.name} active`}
                checked={profile.active}
                onCheckedChange={() =>
                  void change(profile.active ? "Turning the profile off" : "Turning the profile on", {
                    kind: "toggle_profile",
                    name: profile.name,
                  })
                }
              />
            </>
          }
        />
      ))}
      {editingProfile && (
        <ProfileSkills profile={editingProfile} view={view} change={change} onClose={() => setEditing(null)} />
      )}
      {renaming && (
        <RenameDialog
          from={renaming}
          taken={view.profiles.map((profile) => profile.name)}
          onRename={(to) => change("Renaming the profile", { kind: "rename_profile", from: renaming, to })}
          onClose={() => setRenaming(null)}
        />
      )}
      {deleting && (
        <ConfirmDialog
          title={`Delete ${deleting}?`}
          description="The profile and its list go; the skills stay installed."
          confirmLabel="Delete"
          danger
          onConfirm={() => change("Deleting the profile", { kind: "delete_profile", name: deleting })}
          onClose={() => setDeleting(null)}
        />
      )}
    </ToolSection>
  );
}

function ProfileSkills({
  profile,
  view,
  change,
  onClose,
}: {
  profile: ProfileRow;
  view: SkillsView;
  change: (what: string, next: SkillChange) => Promise<boolean>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [search, setSearch] = useState("");
  const query = useDeferredValue(search);
  const holds = (skill: SkillRow) =>
    profile.entries.includes(skill.name) || (!!skill.source && profile.entries.includes(skill.source));
  const shown = view.skills.filter((skill) => matchesSkill(skill, query));
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup className="w-[min(96vw,36rem)]">
        <DialogHeader
          title={`Skills in ${profile.name}`}
          description="A repo entry covers every skill from it, including ones installed later."
        />
        <DialogBody>
          <div className="flex flex-col gap-3">
            {view.repos.length > 0 && (
              <fieldset className="flex flex-col gap-1.5">
                <legend className="mb-1 text-sm font-medium">Repos</legend>
                {view.repos.map((source) => (
                  <Checkbox
                    key={source}
                    label={source}
                    checked={profile.entries.includes(source)}
                    onCheckedChange={() =>
                      void change("Changing the profile", {
                        kind: "toggle_profile_repo",
                        profile: profile.name,
                        source,
                      })
                    }
                  />
                ))}
              </fieldset>
            )}
            <Input
              label="Search skills"
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              type="search"
            />
            <fieldset className="relative -m-1 flex max-h-80 flex-col gap-1.5 overflow-y-auto p-1">
              <legend className="sr-only">Skills</legend>
              {shown.map((skill) => (
                <Checkbox
                  key={skill.path}
                  label={skill.name}
                  description={
                    skill.source
                      ? `${skill.source}${profile.entries.includes(skill.source) ? " (through its repo)" : ""}`
                      : undefined
                  }
                  checked={holds(skill)}
                  onCheckedChange={() =>
                    void change("Changing the profile", {
                      kind: "toggle_profile_skill",
                      profile: profile.name,
                      skill: skill.name,
                    })
                  }
                />
              ))}
              {shown.length === 0 && <p className="text-xs text-secondary">No skill matches.</p>}
            </fieldset>
            <div className="flex justify-end pt-1">
              <Button variant="primary" onClick={onClose}>
                {t("Done")}
              </Button>
            </div>
          </div>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function RenameDialog({
  from,
  taken,
  onRename,
  onClose,
}: {
  from: string;
  taken: string[];
  onRename: (to: string) => Promise<boolean>;
  onClose: () => void;
}) {
  const t = useTranslation();
  const [to, setTo] = useState(from);
  const [problem, setProblem] = useState<string | null>(null);
  const [working, setWorking] = useState(false);
  const submit = async () => {
    const name = to.trim();
    if (!PROFILE.test(name)) return setProblem("Use up to 40 letters, digits, - and _.");
    if (name !== from && taken.includes(name)) return setProblem("A profile with this name exists.");
    setWorking(true);
    const done = name === from || (await onRename(name));
    setWorking(false);
    if (done) onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !working && onClose()}>
      <DialogPopup className="w-[min(96vw,28rem)]">
        <DialogHeader
          title={t("Rename {name}", { name: from })}
          description="Active profiles keep their state under the new name."
        />
        <DialogBody>
          <form
            className="flex flex-col gap-3"
            onSubmit={(event) => {
              event.preventDefault();
              void submit();
            }}
          >
            <Input
              label={t("Name")}
              value={to}
              error={problem ?? undefined}
              autoFocus
              onChange={(event) => setTo(event.target.value)}
            />
            <div className="flex justify-end gap-2">
              <Button type="button" variant="ghost" onClick={onClose} disabled={working}>
                {t("Cancel")}
              </Button>
              <Button type="submit" variant="primary" loading={working}>
                {t("Rename")}
              </Button>
            </div>
          </form>
        </DialogBody>
      </DialogPopup>
    </Dialog>
  );
}

function SkillSuggestions({ scope, view, query }: { scope?: SkillScope; view: SkillsView; query: string }) {
  const t = useTranslation();
  const { keys, project, environment } = useSkillVisibility(scope);
  const [problem, setProblem] = useState(false);
  const commands = useQuery({
    queryKey: ["suggested-skills", scope?.id],
    enabled: !!scope,
    gcTime: 0,
    queryFn: async () => {
      if (!scope) return [];
      const { records } = await sessionRecords(scope.id);
      const event = records.findLast(({ event }) => event.type === "commands")?.event;
      return event?.type === "commands"
        ? event.commands.filter(({ name }) => name.startsWith("skill:")).map(({ name }) => name.slice(6))
        : [];
    },
  });
  const names = new Set([...(commands.data ?? []), ...environment, ...project]);
  if (!scope?.remote_host) for (const skill of view.skills) names.add(skill.name);
  const shown = [...names].filter((name) => name.toLowerCase().includes(query.trim().toLowerCase())).sort();
  const toggle = (name: string, key: string, hidden: boolean, where: string) => (
    <Button
      variant="ghost"
      size="sm"
      aria-label={`${hidden ? "Show" : t("Hide")} in ${where}: ${name}`}
      onClick={() => {
        try {
          setSkillHidden(key, name, !hidden);
          setProblem(false);
        } catch {
          setProblem(true);
        }
      }}
    >
      {hidden ? "Show" : t("Hide")} in {where}
    </Button>
  );
  return (
    <ToolSection
      id="tools-skill-suggestions"
      title="Skill suggestions"
      description={
        <>
          Choose which skills appear in the /, $ and : menus for {scope?.remote_host || "this device"}
          {keys.project && (
            <>
              {" "}
              and <Mono>{scope?.remote_cwd || scope?.project}</Mono>
            </>
          )}
          . Hiding a suggestion in either place leaves the skill available to the agent.
        </>
      }
    >
      {problem && <p role="alert">Could not save your skill suggestions on this device.</p>}
      {commands.isError && <p role="alert">Could not read the skills in this thread.</p>}
      {!shown.length && !commands.isLoading && <GroupNote>No matching skill suggestions.</GroupNote>}
      {shown.map((name) => (
        <ToolRow
          key={name}
          title={name}
          description={
            environment.includes(name) || project.includes(name) ? "Hidden from suggestions" : "Shown when available"
          }
          control={
            <>
              {toggle(name, keys.environment, environment.includes(name), "this environment")}
              {keys.project && toggle(name, keys.project, project.includes(name), "this project")}
            </>
          }
        />
      ))}
    </ToolSection>
  );
}
