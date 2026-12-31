// The window's side of the desktop shell (ade/host/src/desktop.rs), after T3 Code's `apps/desktop` and its page-side
// coordinators at 3f4e5a2: what the application menu asks of the page, `agent://` links, folders from `agent app` and
// from later launches, "Paste as Text", the Alt-tap menu, and the custom frontend.
//
// `<Desktop>` is mounted once, in the main window. The commands are `keys.ts` commands like every other: the
// workspace's `run` hands the `desktop::` ones to `runDesktopCommand`. No second router and no second shortcut
// system: a link opens a session through the workspace's own functions.
import { Button } from "@rokartur/ui/button";
import { Dialog, DialogBody, DialogHeader, DialogPopup } from "@rokartur/ui/dialog";
import { useQueryClient, type QueryClient } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { openNotification } from "./session-notifications";
import { CLONES_KEY, notify } from "./add-project-toasts";
import { interpolate, useLocale, type Translate, useTranslation } from "./internationalization";
import { DEFAULT_ACCESS } from "./linked-hosts-model";
import { linkedHostsEnable, linkedHostsLink, linkedHostsView } from "./linked-hosts-ipc";
import { MENU_ORIGIN_Y, watchAltMenuTap } from "./desktop-alt-tap";
import { copyPromptLink, copySessionReference, type CopyWorld } from "./desktop-copy";
import { FrontendLayer, FrontendPicker } from "./desktop-frontend";
import {
  CONTROL_EVENT,
  controlReply,
  errorText,
  frontendRestore,
  frontendState,
  LINKS_EVENT,
  MENU_EVENT,
  menuAction,
  menuLocale,
  menuPopup,
  NOTICE_EVENT,
  OPENED_EVENT,
  pasteText,
  takeControl,
  takeLinks,
  takeOpened,
  useDesktopEvent,
  useDesktopState,
  useFrontendState,
  type Action,
  type ControlCode,
  type MenuRequest,
  type Notice,
} from "./desktop-ipc";
import { composerDraft } from "./desktop-linked-prompt";
import {
  agentFor,
  decideNewThreadLink,
  draftOf,
  LINK_FAILED,
  makeSequence,
  pendingPrompts,
  projectsOf,
  PROMPT_FAILED,
  providerNote,
  pullRequestName,
  readLink,
  readPairing,
  repositoryName,
  type LinkProject,
  type LinkWorld,
  type WebLink,
} from "./desktop-links";
import { installPasteAsText, installPrimaryPasteGuard, makePasteArm, requestPasteAsText } from "./desktop-paste";
import type { NewThreadLink, PromptLinkPullRequest, PromptLinkRepository } from "./desktop-prompt-link";
import { environmentSave, environmentsView } from "./environment-ipc";
import { nameProblem } from "./environment-model";
import { forgeLinks, forgeRepo, forgeSettings, linkSession } from "./forge-ipc";
import { agentsOnPath, menuKeys, projects, sessions as readSessions, type SessionInfo } from "./ipc";
import { useKeys } from "./keys";
import { getMemoryEditor, subscribeMemory } from "./memory-document";
import { MENU_COMMANDS, menuKeyTable } from "./menu-keys";
import { isScratch } from "./navigation";
import { addFolder, sourcesInfo, startClone } from "./project-sources-ipc";
import {
  getAddProjectInitialQuery,
  getCloneDestinationPath,
  getCloneDirectoryPath,
  resolveProjectPathForDispatch,
} from "./project-sources-model";
import { offeredProviders, providerAgents } from "./providers";
import { providersView } from "./providers-ipc";
import { tellUnsaved } from "./unsaved";

/** The query the Environments page reads (`ENVIRONMENTS_QUERY` in environment-page.tsx), named here so the shell does
 * not pull that page into the window's first chunk. */
const ENVIRONMENTS_QUERY = ["environments"] as const;

export const DESKTOP_COMMANDS = [
  ...(Object.keys(MENU_COMMANDS) as (keyof typeof MENU_COMMANDS)[]),
  "desktop::RestoreFrontend",
  "desktop::CopyPromptLink",
  "desktop::CopyPromptLinkWithContext",
  "desktop::CopyReference",
] as const;
export type DesktopCommand = (typeof DESKTOP_COMMANDS)[number];

export const isDesktopCommand = (id: string): id is DesktopCommand =>
  (DESKTOP_COMMANDS as readonly string[]).includes(id);

const copyWorld: CopyWorld = {
  draft: composerDraft,
  remote: async (session) => (await forgeRepo({ session })).remote,
  links: forgeLinks,
  write: (text) => navigator.clipboard.writeText(text),
  notify,
};

const failed = (title: string) => (error: unknown) => notify({ type: "error", title, description: errorText(error) });

/**
 * Carries out a `desktop::` command and returns true; false for any other id, which is the caller's. `session` is the
 * session in front, whose draft and pull request the copy commands read.
 */
export function runDesktopCommand(id: string, context: { session: string | null }): boolean {
  if (!isDesktopCommand(id)) return false;
  if (id in MENU_COMMANDS) {
    // The same path as a click on the menu's item: the app does it, and asks the page where the page takes part.
    void menuAction(MENU_COMMANDS[id as keyof typeof MENU_COMMANDS]).catch(failed("The command did not finish"));
    return true;
  }
  if (id === "desktop::RestoreFrontend") {
    void (async () => {
      const state = await frontendState();
      if (state.saved === null) {
        return notify({ type: "info", title: "The bundled frontend is already in use" });
      }
      // The `desktop-frontend` event carries the new state to the window.
      await frontendRestore();
    })().catch(failed("Could not restore the bundled frontend"));
    return true;
  }
  if (id === "desktop::CopyReference") void copySessionReference(context.session, copyWorld);
  else void copyPromptLink(context.session, id === "desktop::CopyPromptLinkWithContext", copyWorld);
  return true;
}

/**
 * What every window of the app does for the shell: reads its state (which puts the saved zoom on the window), takes
 * "Paste as Text", pops the menu up on a lone Alt tap off macOS, and stops a middle click from pasting where the
 * desktop turned that off. `onMenu` gets the other requests of the menu.
 */
function useDesktopWindow(onMenu: (action: Action) => void) {
  const state = useDesktopState().data;
  const [arm] = useState(() => makePasteArm());
  useEffect(() => installPasteAsText(window, arm), [arm]);
  useEffect(() => {
    const tell = () => tellUnsaved("memory", getMemoryEditor() !== null);
    tell();
    return subscribeMemory(tell);
  }, []);
  useDesktopEvent<MenuRequest>(MENU_EVENT, ({ action }) => {
    if (action !== "paste-as-text") return onMenu(action);
    void requestPasteAsText(document.activeElement, arm, pasteText).catch(failed("Could not paste as text"));
  });
  const platform = state?.platform;
  useEffect(() => {
    if (platform === undefined || platform === "macos") return;
    const y = MENU_ORIGIN_Y[platform];
    return watchAltMenuTap(window, () => void menuPopup(0, y).catch(failed("The menu did not open")));
  }, [platform]);
  const primaryPaste = state?.primary_paste;
  useEffect(() => {
    if (primaryPaste === false) return installPrimaryPasteGuard(window);
  }, [primaryPaste]);
  return state;
}

/** For a window popped out of the main one: its zoom, "Paste as Text", the Alt-tap menu and the middle-click switch. */
export function DesktopPopout() {
  useDesktopWindow(() => undefined);
  return null;
}

export type DesktopProps = {
  /** Every session, as the `sessions` query has them; undefined until it has answered. Links wait for it. */
  sessions: readonly SessionInfo[] | undefined;
  /** The session in front. */
  current: SessionInfo | null;
  openSettings: (title?: string) => void;
  /** Brings session `id` to the front. */
  openSession: (id: string) => void;
  revealNotification: (id: string) => void;
  /** Opens the project at `path`: its session when it has one, else a new one. */
  openProject: (path: string) => Promise<void>;
  /** Starts a session in `project` ("" for none) with the agent `command` ([] for the default); resolves to its id. */
  newSession: (project: string, command: string[]) => Promise<string>;
  /** Shows a web page or a local file in a browser tab: beside the session whose browser is open, else in a new one. */
  openWebPage: (url: string) => Promise<void>;
  /** Shows a pull request of the project at `path` in the pull requests view. */
  openPullRequest: (path: string, number: number) => Promise<void>;
  /** Saves what the page holds (drafts, editor buffers, the layout) before a reload; rejects to stay. */
  save: () => Promise<void>;
  checkForUpdates: () => void;
};

/** What a link may ask the person before it opens anything. */
export type LinkQuestion =
  | { kind: "missing-repository"; repository: PromptLinkRepository; destination: string }
  | { kind: "pull-request"; project: LinkProject; pullRequest: PromptLinkPullRequest }
  | { kind: "pair"; origin: string; machine: string }
  /** `off`: linked environments are off here, and a yes turns them on. */
  | { kind: "link"; origin: string; off: boolean };
type Asked = { question: LinkQuestion; answer: (answer: string | null) => void };

/** What a link's dialog says and offers. A plain function: the tests read it without a window. */
export function linkQuestion(
  asked: LinkQuestion,
  t: Translate = interpolate,
): {
  title: string;
  body: string;
  actions: { label: string; answer: string; primary: boolean }[];
} {
  switch (asked.kind) {
    case "missing-repository": {
      const name = repositoryName(asked.repository);
      return {
        title: `You don't have ${name}`,
        body: `Clone it to ${asked.destination} to work on it here, or start without a project.`,
        actions: [
          { label: `Clone ${name}`, answer: "clone", primary: true },
          { label: "Use without project", answer: "without", primary: false },
        ],
      };
    }
    case "pull-request":
      return {
        title: `Work on ${pullRequestName(asked.pullRequest)}?`,
        body: `This starts a new session in ${asked.project.name}, linked to the pull request, with the link's prompt and the pull request's address in its draft. Nothing is sent. Agent does not check out the pull request's branch: the session works in the project's folder as it is.`,
        actions: [{ label: "Start session", answer: "start", primary: true }],
      };
    case "pair":
      return {
        title: `Add the computer at ${asked.origin}?`,
        body: `Agent adds ${asked.machine} to your environments by its Tailscale machine name and reaches it over your tailnet. The rest of the link's address is not used.`,
        actions: [{ label: "Add computer", answer: "add", primary: true }],
      };
    case "link":
      return {
        title: t("Link the computer at {origin}?", { origin: asked.origin }),
        body: [
          t(
            "Agents here can then start sessions there, which ask before commands and file changes. The link's code works once: continue only if you trust whoever made it.",
          ),
          asked.off ? t("Linked environments are off on this computer. Continuing turns them on.") : "",
        ]
          .filter(Boolean)
          .join(" "),
        actions: [{ label: t("Link computer"), answer: "link", primary: true }],
      };
  }
}

export function LinkQuestionBody({
  body,
  actions,
  onAnswer,
}: {
  body: string;
  actions: { label: string; answer: string; primary: boolean }[];
  onAnswer: (answer: string | null) => void;
}) {
  const t = useTranslation();
  return (
    <div className="grid gap-3 text-sm">
      <p>{body}</p>
      <div className="flex flex-wrap justify-end gap-2">
        <Button size="sm" variant="ghost" onClick={() => onAnswer(null)}>
          {t("Cancel")}
        </Button>
        {actions.map((action) => (
          <Button
            key={action.answer}
            size="sm"
            variant={action.primary ? "primary" : "secondary"}
            onClick={() => onAnswer(action.answer)}
          >
            {action.label}
          </Button>
        ))}
      </div>
    </div>
  );
}

/** The agents a link's `provider` may name: the enabled, installed ones, as the composer's picker lists them. */
async function startableAgents(client: QueryClient, project: string) {
  try {
    const view = await client.fetchQuery({ queryKey: ["providers"], queryFn: providersView, staleTime: 30_000 });
    return providerAgents({ ...view, providers: offeredProviders(view) }, project);
  } catch {
    // An installation that only finds agents on PATH.
    return agentsOnPath();
  }
}

/** This load of the page, so the app gives up what an earlier load took and never answered. */
const PAGE = crypto.randomUUID();

/** What waits in the app for the page to take. */
const ARRIVALS = ["links", "opened", "control"] as const;
type Arrival = (typeof ARRIVALS)[number];
const ARRIVAL_FAILED: Record<Arrival, string> = {
  links: LINK_FAILED,
  opened: "Could not open what was asked for",
  control: "Could not answer `agent app`",
};

export function Desktop(props: DesktopProps) {
  const { catalogLocale, translate: t } = useLocale();
  useEffect(() => {
    void menuLocale(catalogLocale).catch(failed("The application menu language did not change"));
  }, [catalogLocale]);
  const keys = useKeys();
  useEffect(() => void menuKeys(menuKeyTable(keys)), [keys]);
  const client = useQueryClient();
  const [picker, setPicker] = useState(false);
  const [asked, setAsked] = useState<Asked | null>(null);
  const frontend = useFrontendState().data;

  useDesktopWindow((action) => {
    if (action === "settings") return props.openSettings();
    if (action === "check-for-updates") return props.checkForUpdates();
    if (action === "custom-frontend") return setPicker(true);
    if (action === "toggle-dev-tools")
      return void invoke("toggle_dev_tools").catch(failed("The command did not finish"));
    if (action !== "reload" && action !== "force-reload") return;
    // The page has the reload from here: the app's own timer stops, so a slow or failed save loses nothing.
    void (async () => {
      await menuAction("reload-held");
      try {
        await props.save();
      } catch (error) {
        return notify({
          type: "error",
          title: "Agent did not reload",
          description: `Saving failed: ${errorText(error)} Nothing was lost: the window is as it was. Reload again once that is fixed.`,
          duration: Infinity,
        });
      }
      await menuAction(action === "reload" ? "reload-now" : "force-reload-now");
    })().catch(failed("Agent did not reload"));
  });
  useDesktopEvent<Notice>(NOTICE_EVENT, ({ message }) =>
    notify({ type: "error", title: "The menu's action did not finish", description: message, duration: Infinity }),
  );

  /** Shows the dialog for `question` and resolves to the action the person chose; null when they backed out. */
  const ask = (question: LinkQuestion) =>
    new Promise<string | null>((resolve) =>
      setAsked({
        question,
        answer: (answer) => {
          setAsked(null);
          resolve(answer);
        },
      }),
    );

  /** A new session with the link's draft waiting for its composer. Nothing is sent. */
  const startDraft = async (project: string, link: NewThreadLink, withPullRequestUrl: boolean) => {
    let command: string[] = [];
    let provider: string | null = null;
    const notes: string[] = [];
    if (link.kind === "new" && link.provider !== null) {
      const agent = agentFor(link.provider, await startableAgents(client, project));
      if (agent === null) notes.push(providerNote(link.provider));
      else {
        command = [...agent.command];
        provider = agent.name;
      }
    }
    let id: string;
    try {
      id = await props.newSession(project, command);
    } catch (error) {
      notify({
        type: "error",
        title: LINK_FAILED,
        description: `Agent could not open a new session: ${errorText(error)} Nothing else was changed.`,
      });
      return null;
    }
    const draft = draftOf(link, withPullRequestUrl);
    if (draft !== null) {
      const model = link.kind === "new" && provider !== null ? link.model : null;
      pendingPrompts.put(id, { prompt: draft, model, provider, notes });
    }
    return id;
  };

  const cloneDestination = async (repository: PromptLinkRepository) => {
    const { platform, add_project_base_directory, ghq_clone_layout } = await sourcesInfo();
    const typed = getCloneDestinationPath(
      getAddProjectInitialQuery(add_project_base_directory),
      getCloneDirectoryPath(repository.url, ghq_clone_layout),
    );
    return resolveProjectPathForDispatch(typed, null, platform);
  };

  const world: LinkWorld = {
    sessions: props.sessions ?? [],
    currentProject: props.current && !isScratch(props.current) ? props.current.project : null,
    projects,
    remoteOf: async (project) => (await forgeRepo({ project })).remote,
    pullRequestsOf: async (session) => (await forgeLinks(session)).filter((linked) => linked.kind === "pr"),
  };

  /** A page the OS handed over: a connected project's pull request goes to its own view, unless Settings says not to. */
  const openWeb = async ({ url, pullRequest }: WebLink) => {
    if (pullRequest !== null && (await forgeSettings()).pr_links_open_in_app) {
      const [project] = await projectsOf(pullRequest.repository, world);
      if (project !== undefined) return props.openPullRequest(project.path, pullRequest.number);
    }
    await props.openWebPage(url);
  };

  const openNew = async (link: NewThreadLink) => {
    const decision = await decideNewThreadLink(link, world);
    if (decision.kind === "session") {
      props.openSession(decision.session);
      if (link.prompt !== null) {
        pendingPrompts.put(decision.session, { prompt: link.prompt, model: null, provider: null, notes: [] });
      }
      return;
    }
    if (decision.kind === "scratch") return void (await startDraft("", link, false));
    if (decision.kind === "draft") return void (await startDraft(decision.project.path, link, false));
    if (decision.kind === "pull-request") {
      const { project, pullRequest } = decision;
      if ((await ask({ kind: "pull-request", project, pullRequest })) === null) return;
      const id = await startDraft(project.path, link, true);
      if (id === null) return;
      await linkSession(id, "pull_requests", pullRequest.number).catch((error: unknown) =>
        notify({
          type: "warning",
          title: "The session is not linked to the pull request",
          description: `${errorText(error)} The session and its draft are there; link it from the session's pull requests.`,
        }),
      );
      return;
    }
    const { repository } = decision;
    const destination = await cloneDestination(repository);
    const answer = await ask({ kind: "missing-repository", repository, destination });
    if (answer === null) return;
    if (answer === "without") return void (await startDraft("", link, true));
    let cloned: string;
    try {
      cloned = (await startClone(repository.url, destination, null, null)).path;
    } catch (error) {
      return notify({
        type: "error",
        title: "Clone failed",
        description: `${errorText(error)} Nothing was added; the link opened nothing.`,
      });
    }
    await Promise.all(
      [CLONES_KEY, ["projects"], ["sidebar"]].map((queryKey) => client.invalidateQueries({ queryKey })),
    );
    if (link.kind === "pull-request") {
      return notify({
        type: "info",
        title: `Cloning ${repositoryName(repository)}`,
        description: "Open this link again when the clone finishes.",
      });
    }
    await startDraft(cloned, link, false);
  };

  /** The pairing links this run already acted on: a second click on the same link does nothing, as in T3 Code. */
  const [paired] = useState(() => new Set<string>());
  /** Links the computer the link names. Any page can open a link, so its code is spent only after a yes. */
  const pairByCode = async (url: string, origin: string, code: string) => {
    const refused = (description: string) =>
      notify({ type: "error", title: t("Could not link the computer"), description });
    try {
      const { enabled, locked } = await linkedHostsView();
      if (locked) return refused(locked);
      if ((await ask({ kind: "link", origin, off: !enabled })) === null) return;
      if (!enabled) await linkedHostsEnable(true);
      const { linked } = await linkedHostsLink(origin, code, DEFAULT_ACCESS, "off", null);
      paired.add(url);
      notify({
        type: "success",
        title: t("Computer linked"),
        description: t("{name} is in Settings → Environments → Linked environments.", { name: linked.label }),
      });
    } catch (error) {
      refused(errorText(error));
    }
  };

  const pair = async (url: string) => {
    if (paired.has(url)) return;
    const pairing = readPairing(url, nameProblem);
    if (!pairing.ok)
      return notify({ type: "error", title: "Could not add the computer", description: t(pairing.problem) });
    if (pairing.kind === "code") return pairByCode(url, pairing.origin, pairing.code);
    const listed = await client.fetchQuery({ queryKey: ENVIRONMENTS_QUERY, queryFn: environmentsView });
    if (listed.hosts.some((host) => host.id.toLowerCase() === pairing.machine.toLowerCase())) {
      paired.add(url);
      return notify({ type: "info", title: `${pairing.machine} is already in your environments` });
    }
    const { origin, machine } = pairing;
    if ((await ask({ kind: "pair", origin, machine })) === null) return;
    try {
      client.setQueryData(ENVIRONMENTS_QUERY, await environmentSave(machine));
    } catch (error) {
      return notify({
        type: "error",
        title: "Could not add the computer",
        description: `${errorText(error)} Nothing was added.`,
      });
    }
    paired.add(url);
    notify({
      type: "success",
      title: "Computer added",
      description: `${machine} is saved and will reconnect when Agent starts.`,
    });
  };

  const openLink = async (raw: string) => {
    try {
      const link = readLink(raw, props.sessions ?? []);
      if (link.kind === "problem") return notify({ type: "error", title: link.title, description: link.message });
      if (link.kind === "web") return await openWeb(link);
      if (link.kind === "pair") return await pair(link.url);
      if (link.kind === "new") return await openNew(link.link);
      props.openSession(link.session);
      if (link.promptProblem !== null) {
        notify({ type: "error", title: PROMPT_FAILED, description: link.promptProblem });
      } else if (link.prompt !== null) {
        pendingPrompts.put(link.session, { prompt: link.prompt, model: null, provider: null, notes: [] });
      }
    } catch (error) {
      notify({
        type: "error",
        title: LINK_FAILED,
        description: `${errorText(error)} Your draft and the open session are as they were.`,
      });
    }
  };

  /** Adds `dir` as a project when it is none yet, opens it, and says which session shows it: null when none started. */
  const openFolder = async (dir: string): Promise<{ project: string; session: string | null }> => {
    const folder = await addFolder(dir, null, false);
    try {
      await props.openProject(folder.path);
    } catch (error) {
      notify({ type: "error", title: errorText(error) });
      return { project: folder.path, session: null };
    }
    const listed = await client.fetchQuery({ queryKey: ["sessions"], queryFn: readSessions, staleTime: 0 });
    const session = listed.find((item) => item.project === folder.path && !isScratch(item));
    return { project: folder.path, session: session?.id ?? null };
  };

  const takeAll = async (what: Arrival) => {
    if (what === "links") return void links.push(await takeLinks());
    if (what === "opened") {
      for (const item of await takeOpened()) {
        if (item.kind === "project") {
          await openFolder(item.dir).catch((error: unknown) =>
            notify({
              type: "error",
              title: `Could not open ${item.dir}`,
              description: `${errorText(error)} Nothing was changed.`,
            }),
          );
        } else {
          const id = item.kind === "thread" ? item.id : String(item.session);
          await openNotification(client, id, props.revealNotification);
        }
      }
      return;
    }
    // `agent app [path]`: each request is answered, so the command in the terminal can say what happened.
    for (let request = await takeControl(PAGE); request !== null; request = await takeControl(PAGE)) {
      const { request_id, workspace_root } = request;
      const refuse = (code: ControlCode, message: string) => controlReply({ request_id, code, message });
      let opened: Awaited<ReturnType<typeof openFolder>>;
      try {
        opened = await openFolder(workspace_root);
      } catch (error) {
        await refuse("project-create-failed", `Agent could not open the folder: ${errorText(error)}`);
        continue;
      }
      if (opened.session === null) {
        await refuse(
          "thread-open-failed",
          "Agent opened the folder but no session shows it. Open it from the sidebar.",
        );
        continue;
      }
      await controlReply({ request_id, project: opened.project, session: opened.session });
    }
  };

  // The functions above read this render's props. What runs later (a queued link, an event) calls the latest ones.
  const live = useRef({ openLink, takeAll });
  useLayoutEffect(() => {
    live.current = { openLink, takeAll };
  });
  // One link at a time, in the order they arrived; a link that asks something holds the ones behind it.
  const [links] = useState(() => makeSequence<string>((raw) => live.current.openLink(raw)));

  // What arrived before the page could act waits in the app: it is taken once the sessions are known, then on each
  // event.
  const ready = props.sessions !== undefined;
  const take = (what: Arrival) => {
    if (ready) void live.current.takeAll(what).catch(failed(ARRIVAL_FAILED[what]));
  };
  useEffect(() => {
    if (!ready) return;
    for (const what of ARRIVALS) void live.current.takeAll(what).catch(failed(ARRIVAL_FAILED[what]));
  }, [ready]);
  useDesktopEvent(LINKS_EVENT, () => take("links"));
  useDesktopEvent(OPENED_EVENT, () => take("opened"));
  useDesktopEvent(CONTROL_EVENT, () => take("control"));

  const shown = asked && linkQuestion(asked.question, t);
  return (
    <>
      <FrontendLayer />
      {picker && <FrontendPicker saved={frontend?.saved ?? null} close={() => setPicker(false)} />}
      {asked && shown && (
        <Dialog open onOpenChange={(open) => !open && asked.answer(null)}>
          <DialogPopup className="w-[30rem] max-w-[94vw]">
            <DialogHeader title={shown.title} />
            <DialogBody>
              <LinkQuestionBody body={shown.body} actions={shown.actions} onAnswer={asked.answer} />
            </DialogBody>
          </DialogPopup>
        </Dialog>
      )}
    </>
  );
}
