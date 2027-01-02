// The form a bot's profile is made and changed in, and what a new one can start from.
import { Button } from "@rokartur/ui/button";
import { Checkbox } from "@rokartur/ui/checkbox";
import { Input } from "@rokartur/ui/input";
import { Switch } from "@rokartur/ui/switch";
import { Textarea } from "@rokartur/ui/textarea";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { errorText, folderName } from "./automations-model";
import { tint } from "./bots-faces";
import { Figure } from "./bots-figure";
import { avatarOf, COLOR_NAMES, DRAWING_NAMES, FIGURE_COLORS, figureOf } from "./bots-figures";
import { botsDraft, botsOptions, botsShared, NEW_BOT, type Bot } from "./bots-ipc";
import { groupNames } from "./bots-model";
import { land, react } from "./bots-motion";
import { Choice, Notices, PageHead, type PageProps } from "./bots-parts";
import { TEMPLATES } from "./bots-templates";
import { useDeviceState } from "./device-ipc";
import { msg, useTranslation } from "./internationalization";
import { agentsOnPath, projects as listProjects, type ConfigOption } from "./ipc";
import { pickFolder } from "./project-sources-ipc";

const GROUPS: [string, string][] = [
  ["sessions", msg("Threads")],
  ["issues", msg("Issues")],
  ["pull_requests", msg("Pull requests and CI")],
  ["computer", msg("Its browser and device")],
];
const lines = (text: string) =>
  text
    .split(/[\n,]/)
    .map((line) => line.trim())
    .filter(Boolean);

/** What a new bot can start with: a wish an agent turns into a profile, a role, or a bot the project keeps. */
function StartFrom({ bot, fill, acts }: { bot: Bot; fill: (from: Partial<Bot>) => void; acts: PageProps["acts"] }) {
  const t = useTranslation();
  const [wish, setWish] = useState("");
  const shared = useQuery({
    queryKey: ["bots-shared", bot.project],
    queryFn: () => botsShared(bot.project),
    enabled: !!bot.project,
    retry: false,
  });
  const draft = async () => {
    const made = await acts.run(
      () => botsDraft(wish, bot.command),
      t("A draft. Read it before you make the bot."),
      "draft",
    );
    if (made) fill({ name: made.name, role: made.role, instructions: made.instructions });
  };
  return (
    <>
      <div role="group" aria-label={t("Templates")} className="bots-starts bots-roles">
        {TEMPLATES.map((one) => (
          <button
            key={one.name}
            type="button"
            className="press"
            onClick={() => fill({ ...one, name: t(one.name), role: t(one.role) })}
          >
            <Figure avatar={one.avatar} size={26} status="idle" />
            <span>
              <strong>{t(one.name)}</strong>
              <span>{t(one.role)}</span>
            </span>
          </button>
        ))}
      </div>
      <Textarea
        label={t("What should it do?")}
        rows={2}
        value={wish}
        placeholder={t("Every morning check the failing tests and open an issue for each new one.")}
        onChange={(event) => setWish(event.target.value)}
      />
      <div>
        <Button
          type="button"
          size="sm"
          variant="secondary"
          disabled={!wish.trim() || !!acts.busy}
          loading={acts.busy === "draft"}
          onClick={() => void draft()}
        >
          {t("Write the profile for me")}
        </Button>
      </div>
      {!!shared.data?.length && (
        <div
          role="group"
          aria-label={t("Bots kept in {project}", { project: folderName(bot.project) })}
          className="bots-starts"
        >
          <p className="bots-quiet">
            {t("Kept in {project}. Whoever changes the repository writes these: read one before you make it.", {
              project: folderName(bot.project),
            })}
          </p>
          {shared.data.map((one) => (
            <button
              key={one.name}
              type="button"
              className="press"
              onClick={() => {
                const { name, role, instructions, avatar, captain, group, skills, model, effort, worktree } = one;
                fill({ name, role, instructions, avatar, captain, group, skills, model, effort, worktree });
              }}
            >
              <strong>{one.name}</strong>
              <span>{one.role}</span>
            </button>
          ))}
        </div>
      )}
      {shared.isError && (
        <p role="alert" className="bots-quiet">
          {errorText(shared.error)}
        </p>
      )}
    </>
  );
}

/** Any figure, for a new bot; never 0, which lets Rust pick one. */
const anyAvatar = () => 1 + Math.floor(Math.random() * DRAWING_NAMES.length * COLOR_NAMES.length);

/** The bot's figure, large and alive, beside every other shape and color. The pointer tries one on; a click keeps it. */
function Look({ avatar, onPick }: { avatar: number; onPick: (avatar: number) => void }) {
  const t = useTranslation();
  const [tried, setTried] = useState<number | null>(null);
  const shown = useRef<HTMLButtonElement>(null);
  const { drawing, color } = figureOf(avatar);
  const pick = (next: number) => {
    setTried(null);
    onPick(next);
    react(shown.current, "cheer");
  };
  const option = (next: number, name: string, on: boolean) => ({
    type: "button" as const,
    className: "press",
    role: "radio",
    "aria-label": t(name),
    "aria-checked": on,
    title: t(name),
    onPointerEnter: () => {
      setTried(next);
      if (next !== avatar) react(shown.current, "perk");
    },
    onPointerLeave: () => setTried(null),
    onClick: () => pick(next),
  });
  return (
    <div className="bots-look">
      <button
        ref={shown}
        type="button"
        className="bots-look-now"
        aria-label={t("Another figure")}
        title={t("Another figure")}
        onClick={() => pick(anyAvatar())}
      >
        <Figure avatar={tried ?? avatar} size={84} status="idle" />
      </button>
      <div className="bots-look-choice">
        <div role="radiogroup" aria-label={t("Figure")} className="bots-figures">
          {DRAWING_NAMES.map((name) => (
            <button key={name} {...option(avatarOf(name, color), name, name === drawing)}>
              <Figure avatar={avatarOf(name, color)} size={24} />
            </button>
          ))}
        </div>
        <div role="radiogroup" aria-label={t("Color")} className="bots-figures bots-colors">
          {COLOR_NAMES.map((name) => (
            <button key={name} {...option(avatarOf(drawing, name), name, name === color)}>
              <span className="bots-swatch" style={{ background: FIGURE_COLORS[name] }} />
            </button>
          ))}
        </div>
      </div>
    </div>
  );
}

const PICKERS = [
  ["model", "model", msg("Model")],
  ["effort", "thought_level", msg("Thinking")],
  ["mode", "mode", msg("Permissions")],
] as const;
const FULL_ACCESS = /^(?:full[- ]?access|full|bypasspermissions|yolo)$/iu;

/** The value once it has stood for a moment. */
function useSettled(value: string) {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    if (value === settled) return;
    const timer = setTimeout(() => setSettled(value), 500);
    return () => clearTimeout(timer);
  }, [value, settled]);
  return settled;
}

/** The agent's own pickers for the sessions this bot starts. A name can be typed when the agent does not list them. */
function Pickers({ bot, set }: { bot: Bot; set: (patch: Partial<Bot>) => void }) {
  const t = useTranslation();
  // Asking starts the agent, so what is typed is not asked about letter by letter.
  const account = useSettled(bot.account);
  const model = useSettled(bot.model);
  const offered = useQuery({
    queryKey: ["bots-options", bot.command, account, model],
    queryFn: () => botsOptions(bot.command, account, model),
    placeholderData: keepPreviousData,
    staleTime: 5 * 60_000,
    retry: false,
  });
  const picker = (category: string): ConfigOption | undefined =>
    offered.data?.find((option) => option.category === category && option.choices.length > 0);
  return (
    <>
      {PICKERS.map(([field, category, label]) => {
        const option = picker(category);
        if (!option && offered.isSuccess && !bot[field]) return null;
        if (!option && !offered.isPending)
          return (
            <Input
              key={field}
              label={t(label)}
              description={t("As the agent names it. Empty for the agent's own choice.")}
              value={bot[field]}
              onChange={(event) => set({ [field]: event.target.value })}
            />
          );
        const own = option?.choices.find((choice) => choice.value === option.current)?.name;
        return (
          <Choice
            key={field}
            label={t(label)}
            value={bot[field]}
            disabled={!option}
            options={[
              ["", own ? t("The agent's own, now {name}", { name: own }) : t("The agent's own")],
              ...(option?.choices ?? []).map(
                (choice) => [choice.value, choice.name || choice.value] as [string, string],
              ),
            ]}
            // Another model has other levels.
            onChange={(next) => set(field === "model" ? { model: next, effort: "" } : { [field]: next })}
          />
        );
      })}
      {offered.isFetching && (
        <p role="status" className="bots-quiet">
          {t("Asking the agent for its models…")}
        </p>
      )}
      {offered.isError && (
        <p role="alert" className="bots-quiet">
          {errorText(offered.error)}
        </p>
      )}
      {FULL_ACCESS.test(bot.mode) && (
        <p className="bots-notice" data-tone="danger">
          {t("Its new threads run every command without asking you, also when an issue or a message started them.")}
        </p>
      )}
    </>
  );
}

/** A whole number, or none: the empty field and 0 both mean no limit. */
function Limit({
  label,
  description,
  value,
  onChange,
}: {
  label: string;
  description: string;
  value: number;
  onChange: (value: number) => void;
}) {
  const t = useTranslation();
  return (
    <Input
      label={label}
      description={description}
      inputMode="numeric"
      placeholder={t("No limit")}
      value={value ? String(value) : ""}
      onChange={(event) => onChange(Math.min(Number(event.target.value.replace(/\D/gu, "")), 1_000_000_000))}
    />
  );
}

export function BotForm({ id, project = "", view, go, close, acts }: PageProps & { id: string; project?: string }) {
  const t = useTranslation();
  const saved = view.bots.find((bot) => bot.id === id);
  // Made once: a change that comes in meanwhile must not take the typed text away.
  const [bot, setBot] = useState<Bot>(
    () =>
      saved ?? {
        ...NEW_BOT,
        project,
        avatar: anyAvatar(),
      },
  );
  /** The user chose the figure, so no template changes it. */
  const [picked, setPicked] = useState(!!saved);
  const [skills, setSkills] = useState(bot.skills.join(", "));
  const set = (patch: Partial<Bot>) => setBot((old) => ({ ...old, ...patch }));
  const found = useQuery({ queryKey: ["agents-on-path"], queryFn: agentsOnPath });
  const folders = useQuery({ queryKey: ["projects"], queryFn: listProjects });
  const devices = useDeviceState();
  const groups = groupNames(view.bots);
  const command = JSON.stringify(bot.command);
  const title = saved ? t("Edit {name}", { name: saved.name }) : t("New bot");
  const save = async () => {
    const made = await acts.change(
      { type: "save", bot: { ...bot, skills: lines(skills) } },
      t("Saved. The next prompt uses it."),
    );
    if (!made) return;
    if (!saved) land(bot.avatar, "cheer");
    go({ page: "bot", id: made });
  };
  return (
    <section aria-label={title} className="bots-page" style={tint(bot)}>
      <PageHead title={title} note={t("Its conversations keep their history whatever you change here.")}>
        {!saved && (
          <Button size="sm" variant="secondary" onClick={() => go({ page: "import", id: "" })}>
            {t("Import from Grok Bot")}
          </Button>
        )}
      </PageHead>
      <Notices acts={acts} />
      <form
        className="bots-scroll bots-form"
        onSubmit={(event) => {
          event.preventDefault();
          void save();
        }}
      >
        <fieldset>
          <legend>{t("Profile")}</legend>
          <Look
            avatar={bot.avatar}
            onPick={(avatar) => {
              setPicked(true);
              set({ avatar });
            }}
          />
          <div className="bots-pair">
            <Input
              label={t("Name")}
              value={bot.name}
              maxLength={60}
              onChange={(event) => set({ name: event.target.value })}
            />
            <Input
              label={t("Role")}
              placeholder={t("Fixes what breaks")}
              value={bot.role}
              onChange={(event) => set({ role: event.target.value })}
            />
          </div>
        </fieldset>
        <fieldset>
          <legend>{t("Job")}</legend>
          {!saved && (
            <StartFrom
              bot={bot}
              acts={acts}
              fill={(from) => {
                set({ ...from, avatar: (!picked && from.avatar) || bot.avatar });
                if (from.skills) setSkills(from.skills.join(", "));
              }}
            />
          )}
          <Textarea
            label={t("Instructions")}
            description={t("Sent with the first prompt of every thread, with its memory.")}
            rows={8}
            value={bot.instructions}
            onChange={(event) => set({ instructions: event.target.value })}
          />
        </fieldset>
        <fieldset>
          <legend>{t("Place")}</legend>
          <Switch
            label={t("Captain")}
            checked={bot.captain}
            onCheckedChange={(captain) => set({ captain: !!captain })}
          />
          {bot.captain ? (
            <div role="group" aria-label={t("Team")} className="bots-checks">
              <p className="bots-quiet">{t("Whom it may hand work to:")}</p>
              {view.bots
                .filter((one) => one.id !== bot.id && one.state !== "archived")
                .map((one) => (
                  <Checkbox
                    key={one.id}
                    label={one.name}
                    checked={bot.team.includes(one.id)}
                    onCheckedChange={(on) =>
                      set({
                        team: on === true ? [...bot.team, one.id] : bot.team.filter((member) => member !== one.id),
                      })
                    }
                  />
                ))}
            </div>
          ) : (
            <Input
              label={t("Group")}
              description={t("Its heading in the panel. Without one it stands right under the captains.")}
              list="bots-groups"
              value={bot.group}
              onChange={(event) => set({ group: event.target.value })}
            />
          )}
          <datalist id="bots-groups">
            {groups.map((name) => (
              <option key={name} value={name} />
            ))}
          </datalist>
          <div className="flex items-end gap-2">
            <div className="flex-1">
              <Choice
                label={t("Project")}
                value={bot.project}
                options={[
                  ["", t("None: a folder of its own")],
                  ...(folders.data ?? []).map((one) => [one.path, one.name] as [string, string]),
                ]}
                onChange={(project) => set({ project })}
              />
            </div>
            <Button
              type="button"
              variant="secondary"
              onClick={() =>
                void acts.run(() => pickFolder(bot.project || null)).then((path) => path && set({ project: path }))
              }
            >
              {t("Choose a folder…")}
            </Button>
          </div>
        </fieldset>
        {/* A bot works without a look in here. */}
        <details>
          <summary>{t("More options")}</summary>
          <fieldset>
            <legend>{t("Agent")}</legend>
            <Choice
              label={t("Agent")}
              value={command === "[]" ? "" : command}
              options={[
                ["", t("Agent")],
                ...(found.data ?? []).map((one) => [JSON.stringify(one.command), one.name] as [string, string]),
              ]}
              onChange={(next) =>
                // Another agent has other models and modes.
                set({ command: next ? (JSON.parse(next) as string[]) : [], model: "", effort: "", mode: "" })
              }
            />
            <p className="bots-quiet">{t("A bot needs an agent that speaks ACP on this computer.")}</p>
            <Pickers key={command} bot={bot} set={set} />
            <Input
              label={t("Agent account")}
              description={t("The account its threads sign in with. A clone starts without it.")}
              value={bot.account}
              onChange={(event) => set({ account: event.target.value })}
            />
            <Input
              label={t("Skills")}
              description={t("Names, separated by commas, it should use when they fit.")}
              value={skills}
              onChange={(event) => setSkills(event.target.value)}
            />
          </fieldset>
          <fieldset>
            <legend>{t("Work")}</legend>
            <Switch
              label={t("New work in a worktree of its own")}
              checked={bot.worktree}
              onCheckedChange={(worktree) => set({ worktree: !!worktree })}
            />
            <p className="bots-quiet">
              {t("In a project with a repository. What it does stays apart from your checkout and from other bots.")}
            </p>
            <Choice
              label={t("Looks for work on its own")}
              value={String(bot.look_every)}
              options={[
                ["0", t("Never")],
                ["1", t("Every hour")],
                ["4", t("Every {hours} hours", { hours: 4 })],
                ["24", t("Every day")],
              ]}
              onChange={(hours) => set({ look_every: Number(hours) })}
            />
            {bot.look_every > 0 && (
              <Switch
                label={t("Start what it finds without asking")}
                checked={bot.look_starts}
                onCheckedChange={(look_starts) => set({ look_starts: !!look_starts })}
              />
            )}
            <p className="bots-quiet">
              {bot.look_every > 0 && bot.look_starts
                ? t(
                    "Up to three jobs a look start by themselves, with the permissions above. What an issue or a page says can lead to one.",
                  )
                : t("It offers what it finds in the Inbox and starts nothing without your yes.")}{" "}
              {t("Each look uses tokens.")}
            </p>
            <Limit
              label={t("Jobs at once")}
              description={t("More wait in the queue.")}
              value={bot.at_once}
              onChange={(at_once) => set({ at_once: Math.min(at_once, 99) })}
            />
            <Limit
              label={t("Tokens in 24 hours")}
              description={t("Once its jobs used them, the next one waits. A scheduled run is reported as failed.")}
              value={bot.daily_tokens}
              onChange={(daily_tokens) => set({ daily_tokens })}
            />
            <Limit
              label={t("Dollars in 24 hours")}
              description={t(
                "Counts what the agent prices its requests at. One that names no price is not held back by it.",
              )}
              value={bot.daily_cost ?? 0}
              onChange={(daily_cost) => set({ daily_cost })}
            />
            <Choice
              label={t("System notifications")}
              value={bot.notify}
              options={[
                ["all", t("When it needs you and when a job ends")],
                ["needed", t("Only when it needs you or fails")],
                ["none", t("None")],
              ]}
              onChange={(notify) => set({ notify: notify as Bot["notify"] })}
            />
          </fieldset>
          <fieldset>
            <legend>{t("Access")}</legend>
            <Choice
              label={t("What its tools may do")}
              value={bot.access}
              options={[
                ["none", t("Nothing: talk and work in its own thread")],
                ["read", t("Read only")],
                ["operate", t("Read and change")],
              ]}
              onChange={(access) => set({ access: access as Bot["access"] })}
            />
            {bot.access !== "none" && (
              <div role="group" aria-label={t("Tools")} className="bots-checks">
                {GROUPS.map(([group, label]) => (
                  <Checkbox
                    key={group}
                    label={t(label)}
                    checked={!bot.tools.length || bot.tools.includes(group)}
                    onCheckedChange={(on) => {
                      const all = GROUPS.map(([one]) => one);
                      const now = bot.tools.length ? bot.tools : all;
                      const next = on === true ? [...now, group] : now.filter((one) => one !== group);
                      // An empty list means every group, so the last one cannot be taken this way.
                      if (next.length) set({ tools: next.length === all.length ? [] : next });
                    }}
                  />
                ))}
              </div>
            )}
            <p className="bots-quiet">
              {t(
                "Merging, an approving review and anything the host asks to confirm always wait for you in the Inbox, for one commit.",
              )}
            </p>
          </fieldset>
          <fieldset>
            <legend>{t("Computer")}</legend>
            <Choice
              label={t("Device")}
              value={bot.computer.device ? `${bot.computer.host}\n${bot.computer.device}` : ""}
              options={[
                ["", devices.data?.enabled ? t("None") : t("None. Turn devices on in Settings → Devices")],
                ...(devices.data?.devices ?? []).map((device) => {
                  const host = devices.data?.hosts.find((one) => one.id === device.host);
                  return [`${device.host}\n${device.id}`, `${device.name}, ${host?.label ?? t("this computer")}`] as [
                    string,
                    string,
                  ];
                }),
              ]}
              onChange={(next) => {
                const [host = "", device = ""] = next.split("\n");
                set({ computer: { ...bot.computer, host, device } });
              }}
            />
            <p className="bots-quiet">
              {t("Its browser is always its own, with sign-ins no other bot and no tab of yours sees.")}
            </p>
          </fieldset>
        </details>
        <div className="flex justify-end gap-2">
          <Button type="button" variant="ghost" onClick={close}>
            {t("Cancel")}
          </Button>
          <Button type="submit" disabled={!bot.name.trim()} loading={acts.busy === "save"}>
            {saved ? t("Save") : t("Make the bot")}
          </Button>
        </div>
      </form>
    </section>
  );
}
