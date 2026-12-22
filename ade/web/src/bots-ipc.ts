// The commands of `ade/tauri/src/bots.rs`. Rust keeps the bots and decides every change; the pages read one view and
// read it again whenever Rust says it changed.
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useQuery, useQueryClient, type QueryClient } from "@tanstack/react-query";
import { useEffect } from "react";
import type { ConfigOption } from "./ipc";
import type {
  Access,
  Action_Serialize,
  Approval_Serialize,
  BotChange_Serialize,
  BotSession,
  BotState,
  Bot_Serialize,
  Changed_Serialize,
  ChannelKind,
  ChannelView_Serialize,
  Channel_Serialize,
  Completeness,
  Connection_Serialize,
  Conversation_Serialize,
  Finding_Serialize,
  Found_Serialize,
  Import_Serialize,
  Item_Serialize,
  JobState,
  Job_Serialize,
  Kind,
  Link,
  Memory_Serialize,
  Message_Serialize,
  Offer_Serialize,
  OpenBot_Serialize,
  Packages_Serialize,
  PlanView_Serialize,
  Room_Serialize,
  Routine_Serialize,
  Scope,
  Value,
  Version_Serialize,
  View_Serialize,
} from "./bots-bindings";

export type Action = Action_Serialize;
export type Approval = Approval_Serialize;
export type Bot = Bot_Serialize;
export type BotChange = BotChange_Serialize;
export type BotsView = View_Serialize;
export type Channel = Channel_Serialize;
export type ChannelView = ChannelView_Serialize;
export type Finding = Finding_Serialize;
export type Found = Found_Serialize;
export type Import = Import_Serialize;
export type Item = Item_Serialize;
export type Job = Job_Serialize;
export type Memory = Memory_Serialize;
export type Message = Message_Serialize;
export type Offer = Offer_Serialize;
export type OpenBot = OpenBot_Serialize;
export type OpenBotConnection = Connection_Serialize;
export type PlanView = PlanView_Serialize;
export type Room = Room_Serialize;
export type Routine = Routine_Serialize;
export type Version = Version_Serialize;
export type { Access, BotSession, BotState, ChannelKind, Completeness, JobState, Kind, Link, Scope };

export const BOTS_KEY = ["bots"] as const;

export const botsView = () => invoke<BotsView>("bots_view");
/** What the bots, or the user through them, did; newest first. An empty id lists all of them. */
export const botsLog = (bot: string) => invoke<Action[]>("bots_log", { bot });
/** Runs one of the session's bot tools for the user, with the bot's access and the read-only mode in force. */
export const botsAct = (session: string, tool: string, input: Value) =>
  invoke<Value>("bots_act", { session, tool, input });

/** The models, thinking levels and permission modes the agent offers: it starts once to list them. */
export const botsOptions = (command: string[], account: string, model: string) =>
  invoke<ConfigOption[]>("bots_options", { command, account, model });
/** The bots a repository keeps in `.agents/bots`, without an id and with no rights. */
export const botsShared = (project: string) => invoke<Bot[]>("bots_shared", { project });
/** A profile an agent writes from a wish. Nothing is saved. */
export const botsDraft = (text: string, command: string[]) => invoke<Bot>("bots_draft", { text, command });

/** The folder Grok Bot keeps on this computer, or "". */
export const importLocal = () => invoke<string>("bots_import_local");
export const importRead = (path: string) => invoke<Packages_Serialize>("bots_import_read", { path });
export const importTake = (path: string, pack: number, chosen: string[], into: string, command: string[]) =>
  invoke<Changed_Serialize>("bots_import_take", { path, package: pack, chosen, into, command });
export const importRun = (id: string, on: boolean) => invoke<BotsView>("bots_import_run", { id, on });
export const importRoutine = (id: string, routine: Routine) => invoke<BotsView>("bots_import_routine", { id, routine });
export const importPlan = (id: string, bot: string) => invoke<PlanView>("bots_import_plan", { id, bot });
export const importApply = (id: string, bot: string, chosen: string[], enable: boolean) =>
  invoke<Changed_Serialize>("bots_import_apply", { id, bot, chosen, enable });
export const importUndo = (id: string) => invoke<BotsView>("bots_import_undo", { id });
export const importHistory = (id: string, conversation: string) =>
  invoke<Conversation_Serialize>("bots_import_history", { id, conversation });
export const importPrompt = () => invoke<string>("bots_import_prompt");

export const channelSave = (channel: Channel) => invoke<BotsView>("bots_channel_save", { channel });
export const channelRemove = (id: string) => invoke<BotsView>("bots_channel_remove", { id });
export const channelTest = (id: string) => invoke<string>("bots_channel_test", { id });

/** The connection to the OpenBot app, and the agents its key reaches now. */
export const openBot = () => invoke<OpenBot>("bots_openbot");
export const openBotSave = (connection: OpenBotConnection) => invoke<OpenBot>("bots_openbot_save", { connection });
/** The command line of an OpenBot agent, as `ade_core::agents::OPENBOT` reads it. */
export const openBotCommand = (agent: string) => ["openbot", agent];
export const isOpenBot = (command: string[]) => command[0] === "openbot";

/** The id of the bot's browser tab, or "" while it has none. A `url` opens there. */
export const botsBrowser = (bot: string, url: string) => invoke<string>("bots_browser", { bot, url });

/** Keeps a file for a message of a group conversation; resolves to its path in the attachment store. */
export const saveRoomFile = async (file: File) =>
  invoke<string>("save_attachment", new Uint8Array(await file.arrayBuffer()), {
    headers: { "name-base64": new TextEncoder().encode(file.name).toBase64(), "agent-room": "1" },
  });

/** Makes the change and shows the view it left at once; resolves to the id of what was made. */
export async function changeBots(client: QueryClient, change: BotChange): Promise<string> {
  try {
    const { view, made } = await invoke<Changed_Serialize>("bots_change", { change });
    client.setQueryData(BOTS_KEY, view);
    return made;
  } catch (error) {
    void client.invalidateQueries({ queryKey: BOTS_KEY });
    throw error;
  }
}

/** The bots, their work and their memory. Off, it reads nothing. */
export function useBots(enabled = true) {
  return useQuery({ queryKey: BOTS_KEY, queryFn: botsView, enabled });
}

/** Reads the bots again whenever Rust or a session says something changed. Mounted once, by the window. */
export function useBotEvents(enabled: boolean) {
  const client = useQueryClient();
  useEffect(() => {
    if (!enabled) return;
    const again = () => void client.invalidateQueries({ queryKey: BOTS_KEY });
    const stops = ["bots", "automations", "session-progress"].map((event) => listen(event, again));
    return () => stops.forEach((stop) => void stop.then((unlisten) => unlisten()));
  }, [client, enabled]);
}

export const NEW_BOT: Bot = {
  id: "",
  name: "",
  role: "",
  instructions: "",
  avatar: 0,
  command: [],
  account: "",
  project: "",
  access: "operate",
  captain: false,
  team: [],
  model: "",
  effort: "",
  mode: "",
  worktree: false,
  at_once: 0,
  daily_tokens: 0,
  daily_cost: 0,
  notify: "all",
  skills: [],
  tools: [],
  computer: { host: "", device: "", taken: false },
  group: "",
  state: "active",
  created: 0,
  updated: 0,
};

export const NEW_JOB: Job = {
  id: "",
  bot: "",
  parent: "",
  after: [],
  title: "",
  prompt: "",
  session: "",
  state: "queued",
  report: "",
  tokens: 0,
  cost: 0,
  budget: 0,
  links: [],
  about: "",
  project: "",
  worktree: false,
  no_merge: false,
  unread: false,
  reported: false,
  room: "",
  next: "",
  seq: 0,
  resumed: 0,
  created: 0,
  updated: 0,
};

export const NEW_CHANNEL: Channel = {
  id: "",
  kind: "slack",
  name: "",
  on: true,
  bot: "",
  target: "",
  account: "",
  imap: "",
  smtp: "",
  secret: "",
  allow: [],
  word: "",
  post: true,
  report: "",
};

export const newMemory = (bot: string, kind: Kind, title = ""): Memory => ({
  id: "",
  bot,
  kind,
  title,
  scope: "private",
  project: "",
  versions: [],
  proposed: null,
  import: "",
});
