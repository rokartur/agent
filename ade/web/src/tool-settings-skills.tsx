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
import { DialogFooter } from "./dialog-footer";
import { Icon } from "./icon";
import { useTranslation } from "./internationalization";
import { changeSkills, type ProfileRow, type SkillChange, type SkillRow } from "./tool-settings-ipc";
import { ConfirmDialog, GroupNote, Mono, StateBadge, ToolRow, ToolSection } from "./tool-settings-layout";
import { matchesSkill, skillState } from "./tool-settings-model";
import type { Act } from "./tool-settings-page";
import type { ToolSettingsView } from "./tool-settings-ipc";

type SkillsView = ToolSettingsView["skills"];

const PROFILE = /^[A-Za-z0-9_-]{1,40}$/;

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
  const t = useTranslation();
  const [search, setSearch] = useState("");
  const query = useDeferredValue(search);
  const change = (what: string, next: SkillChange) => act(what, () => changeSkills(project ?? null, next));
  const shown = view.skills.filter((skill) => matchesSkill(skill, query));
  const active = view.profiles.filter((profile) => profile.active).map((profile) => profile.name);
  const folders = view.context_source === ".agents" ? "~/.agents/skills" : "~/.agents/skills, ~/.claude/skills";

  return (
    <>
      <ToolSection
        id="tools-skills"
        title={t("Skills")}
        description={[
          t("Skills from {folders}: {count}. Hiding a skill hides it in every project.", {
            folders,
            count: view.skills.length,
          }),
          project && !view.project_loaded && t("This project's skills load once you trust it."),
          active.length > 0 && t("Active profiles: {names}.", { names: active.join(", ") }),
        ]
          .filter(Boolean)
          .join(" ")}
        action={
          <Input
            label={t("Search skills")}
            hideLabel
            type="search"
            placeholder={t("Search skills")}
            value={search}
            onChange={(event) => setSearch(event.target.value)}
            className="w-56"
          />
        }
      >
        <ToolRow
          title={t("When a project skill has a global skill's name")}
          description={t("Agent loads one of the two.")}
          control={
            <SegmentedControlRoot
              className="[--text-muted:var(--text-secondary)]"
              label={t("When a project skill has a global skill's name")}
              options={[
                { value: "project", label: t("Project wins") },
                { value: "global", label: t("Global wins") },
              ]}
              value={view.conflict_priority}
              onValueChange={(value) =>
                void change(t("Changing which skill wins"), { kind: "conflict_priority", value })
              }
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
              label={t("Skills from {source}", { source })}
              title={<Mono>{source}</Mono>}
              description={t("Skills installed with npx skills from this repo: {count}.", { count: skills.length })}
              control={
                <Switch
                  aria-label={t("Skills from {source}", { source })}
                  checked={on}
                  onCheckedChange={() =>
                    void change(on ? t("Hiding the repo's skills") : t("Showing the repo's skills"), {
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
          <GroupNote>
            {t("No skills installed. Add some with {command}.", { command: "npx skills add owner/repo" })}
          </GroupNote>
        )}
        {view.skills.length > 0 && shown.length === 0 && (
          <GroupNote>{t("No skill matches “{query}”.", { query })}</GroupNote>
        )}
        {shown.length > 0 && (
          <div role="list" aria-label={t("Skills")}>
            {shown.map((skill) => (
              <div role="listitem" key={skill.path}>
                <SkillItem
                  skill={skill}
                  onToggle={() =>
                    void change(skill.disabled ? t("Showing the skill") : t("Hiding the skill"), {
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
      label={t("Skill {name}", { name: skill.name })}
      title={
        <>
          {skill.name}
          <StateBadge label={t(state.label)} tone={state.tone} />
          <Badge tone="neutral" size="sm">
            {skill.global ? t("Global") : t("Project")}
          </Badge>
          {!skill.model_invocable && (
            <Badge tone="neutral" size="sm" title="disable-model-invocation: true">
              {t("Only by {command}", { command: `/skill:${skill.name}` })}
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
          {skill.shadows && (
            <span>{t("Wins over the skill of the same name in {folder}.", { folder: skill.shadows })}</span>
          )}
          {skill.profiles.length > 0 && <span>{t("In profiles: {names}", { names: skill.profiles.join(", ") })}</span>}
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
    if (!PROFILE.test(trimmed)) return setProblem(t("Use up to 40 letters, digits, - and _."));
    if (view.profiles.some((profile) => profile.name === trimmed))
      return setProblem(t("A profile with this name exists."));
    setProblem(null);
    if (await change(t("Creating the profile"), { kind: "create_profile", name: trimmed })) {
      setName("");
      setEditing(trimmed);
    }
  };

  return (
    <ToolSection
      id="tools-skill-profiles"
      title={t("Skill profiles")}
      description={t(
        "A profile is a set of skills and repos. A skill a profile holds loads only while one of its profiles is active; a skill no profile holds loads unless hidden.",
      )}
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
              label={t("Profile name")}
              hideLabel
              placeholder="frontend"
              value={name}
              error={problem ?? undefined}
              onChange={(event) => setName(event.target.value)}
              className="w-44"
            />
            <Button type="submit" variant="secondary" size="sm" disabled={!name.trim()}>
              <Icon name="plus" className="size-3.5" />
              {t("Create")}
            </Button>
          </form>
        }
      />
      {view.profiles.map((profile) => (
        <ToolRow
          key={profile.name}
          label={t("Profile {name}", { name: profile.name })}
          title={
            <>
              {profile.name}
              {profile.active && <StateBadge label={t("Active")} tone="info" />}
            </>
          }
          description={profile.entries.length ? profile.entries.join(", ") : t("Empty: choose its skills.")}
          control={
            <>
              <Button variant="ghost" size="sm" onClick={() => setEditing(profile.name)}>
                {t("Choose skills…")}
              </Button>
              <Button variant="ghost" size="sm" onClick={() => setRenaming(profile.name)}>
                {t("Rename")}
              </Button>
              <Button variant="ghost" size="sm" onClick={() => setDeleting(profile.name)}>
                {t("Delete")}
              </Button>
              <Switch
                aria-label={t("Enable {title}", { title: profile.name })}
                checked={profile.active}
                onCheckedChange={() =>
                  void change(profile.active ? t("Turning the profile off") : t("Turning the profile on"), {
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
          onRename={(to) => change(t("Renaming the profile"), { kind: "rename_profile", from: renaming, to })}
          onClose={() => setRenaming(null)}
        />
      )}
      {deleting && (
        <ConfirmDialog
          title={t('Delete "{title}"?', { title: deleting })}
          description={t("The profile and its list go; the skills stay installed.")}
          confirmLabel={t("Delete")}
          danger
          onConfirm={() => change(t("Deleting the profile"), { kind: "delete_profile", name: deleting })}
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
  const sourceOf = (source: string) =>
    profile.entries.includes(source) ? t("{source} (through its repo)", { source }) : source;
  return (
    <Dialog open onOpenChange={(open) => !open && onClose()}>
      <DialogPopup size="lg">
        <DialogHeader
          title={t("Skills in {name}", { name: profile.name })}
          description={t("A repo entry covers every skill from it, including ones installed later.")}
        />
        <DialogBody>
          <div className="flex flex-col gap-3">
            {view.repos.length > 0 && (
              <fieldset className="flex flex-col gap-1.5">
                <legend className="mb-1 text-sm font-medium">{t("Repos")}</legend>
                {view.repos.map((source) => (
                  <Checkbox
                    key={source}
                    label={source}
                    checked={profile.entries.includes(source)}
                    onCheckedChange={() =>
                      void change(t("Changing the profile"), {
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
              label={t("Search skills")}
              value={search}
              onChange={(event) => setSearch(event.target.value)}
              type="search"
            />
            <fieldset className="relative -m-1 flex max-h-80 flex-col gap-1.5 overflow-y-auto p-1">
              <legend className="sr-only">{t("Skills")}</legend>
              {shown.map((skill) => (
                <Checkbox
                  key={skill.path}
                  label={skill.name}
                  description={skill.source ? sourceOf(skill.source) : undefined}
                  checked={holds(skill)}
                  onCheckedChange={() =>
                    void change(t("Changing the profile"), {
                      kind: "toggle_profile_skill",
                      profile: profile.name,
                      skill: skill.name,
                    })
                  }
                />
              ))}
              {shown.length === 0 && (
                <p className="text-xs text-muted">{t("No skill matches “{query}”.", { query })}</p>
              )}
            </fieldset>
            <DialogFooter>
              <Button variant="primary" onClick={onClose}>
                {t("Done")}
              </Button>
            </DialogFooter>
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
    if (!PROFILE.test(name)) return setProblem(t("Use up to 40 letters, digits, - and _."));
    if (name !== from && taken.includes(name)) return setProblem(t("A profile with this name exists."));
    setWorking(true);
    const done = name === from || (await onRename(name));
    setWorking(false);
    if (done) onClose();
  };
  return (
    <Dialog open onOpenChange={(open) => !open && !working && onClose()}>
      <DialogPopup size="sm">
        <DialogHeader
          title={t("Rename {name}", { name: from })}
          description={t("Active profiles keep their state under the new name.")}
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
            <DialogFooter>
              <Button type="button" variant="secondary" onClick={onClose} disabled={working}>
                {t("Cancel")}
              </Button>
              <Button type="submit" variant="primary" loading={working}>
                {t("Rename")}
              </Button>
            </DialogFooter>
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
  const toggle = (name: string, key: string, hidden: boolean, label: string) => (
    <Button
      variant="ghost"
      size="sm"
      aria-label={`${label}: ${name}`}
      onClick={() => {
        try {
          setSkillHidden(key, name, !hidden);
          setProblem(false);
        } catch {
          setProblem(true);
        }
      }}
    >
      {label}
    </Button>
  );
  const where = [scope?.remote_host || t("this device"), keys.project && (scope?.remote_cwd || scope?.project)];
  return (
    <ToolSection
      id="tools-skill-suggestions"
      title={t("Skill suggestions")}
      description={t(
        "Choose which skills the menus of /, $ and : show for {places}. Hiding a suggestion leaves the skill available to the agent.",
        { places: where.filter(Boolean).join(", ") },
      )}
    >
      {problem && <GroupNote tone="warning">{t("Could not save your skill suggestions on this device.")}</GroupNote>}
      {commands.isError && <GroupNote tone="warning">{t("Could not read the skills in this thread.")}</GroupNote>}
      {!shown.length && !commands.isLoading && <GroupNote>{t("No matching skill suggestions.")}</GroupNote>}
      {shown.map((name) => {
        const here = environment.includes(name);
        const inProject = project.includes(name);
        return (
          <ToolRow
            key={name}
            title={name}
            description={here || inProject ? t("Hidden from suggestions") : t("Shown when available")}
            control={
              <>
                {toggle(
                  name,
                  keys.environment,
                  here,
                  here ? t("Show in this environment") : t("Hide in this environment"),
                )}
                {keys.project &&
                  toggle(
                    name,
                    keys.project,
                    inProject,
                    inProject ? t("Show in this project") : t("Hide in this project"),
                  )}
              </>
            }
          />
        );
      })}
    </ToolSection>
  );
}
