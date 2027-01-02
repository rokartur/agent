// The paired device's stand-in for the desktop's IPC (MOB-01, MOB-02, MOB-04). The shared views call `invoke` from
// `@tauri-apps/api/core`, which hands every call to `window.__TAURI_INTERNALS__`; on the phone that object is this
// one. It answers each command from one explicit table: a call the computer offers under a scope, a call this device
// answers itself, or a refusal made here, without a request. Whatever the table leaves out, desktop-only work such as
// files, windows, settings and updates, is refused (plans/ade-t3-evidence/mobile.md, "Nigdy przez sieć").
import type { ForgeItem } from "./forge-ipc";
import type { Filed, Listing, Row, Section, Update } from "./ipc";
import {
  DIAGNOSTICS,
  FILES,
  KNOWN_RECORDS,
  LAST_TURNS,
  OPERATE,
  READ,
  RESUMABLE_UPLOADS,
  SOURCE_CONTROL,
  TransportError,
  bytesOfBase64,
  isNetworkError,
  messageFor,
  offers,
  PRIVATE_ATTACHMENTS,
  type Transport,
} from "./mobile-transport";
import {
  argsKey,
  isOfflinePath,
  offlineName,
  randomId,
  type Filing,
  type LocalDraft,
  type Offline,
} from "./mobile-offline";

type Args = Record<string, unknown>;
type Options = { headers?: HeadersInit };
type ChannelRef = { id: number };

/** A read the computer answers; `cache` keeps its answer for when the computer cannot be reached. */
type Remote = { scope: string; cache?: (args: Args) => boolean };

const always = () => true;
const unsearched = (args: Args) => !(args.view as { query?: string } | undefined)?.query;

/** Every call this device may send, with the scope the pairing must hold. The computer checks the same table. */
export const REMOTE: Record<string, Remote> = {
  sessions: { scope: READ, cache: always },
  sidebar: { scope: READ, cache: unsearched },
  projects: { scope: READ, cache: always },
  session_records: { scope: READ },
  mark_seen: { scope: READ },
  attachment_preview: { scope: READ },
  draft_attachment: { scope: READ },
  activity: { scope: READ, cache: always },
  providers_view: { scope: READ, cache: always },
  agents_on_path: { scope: READ, cache: always },
  session_limits: { scope: READ, cache: always },
  // Usage totals and limits are the computer's diagnostics, a scope of their own (T3's `diagnostics:read`).
  usage_summary: { scope: DIAGNOSTICS, cache: always },
  usage_limits: { scope: DIAGNOSTICS, cache: always },
  forge_list: { scope: READ, cache: always },
  forge_query: { scope: READ, cache: always },
  forge_item: { scope: READ, cache: always },
  forge_repo: { scope: READ, cache: always },
  forge_links: { scope: READ, cache: always },
  forge_ci: { scope: READ },
  forge_issue_templates: { scope: READ, cache: always },
  worktree_jobs: { scope: READ },
  search_sessions: { scope: READ },
  // How a message sent under a key ended, when its answer was lost on the way.
  prompt_status: { scope: READ },
  widgets_list: { scope: READ, cache: always },

  send_prompt: { scope: OPERATE },
  cancel_turn: { scope: OPERATE },
  answer: { scope: OPERATE },
  save_draft: { scope: OPERATE },
  save_attachment: { scope: OPERATE },
  session_action: { scope: OPERATE },
  session_save_memory: { scope: OPERATE },
  set_option: { scope: OPERATE },
  switch_agent: { scope: OPERATE },
  warm_session: { scope: OPERATE },
  start_session: { scope: OPERATE },
  rewind_session: { scope: OPERATE },
  cancel_rewind: { scope: OPERATE },
  continue_after_setup: { scope: OPERATE },
  rename_session: { scope: OPERATE },
  file_sessions: { scope: OPERATE },
  restore_sessions: { scope: OPERATE },
  drop_session: { scope: OPERATE },
  set_unread: { scope: OPERATE },
  link_session: { scope: OPERATE },
  unlink_session: { scope: OPERATE },
  // A guide is a side turn of the session's agent; its stops are kept to read offline (MOB-04).
  forge_guide: { scope: OPERATE, cache: always },
  session_failover: { scope: OPERATE },
  session_switch_account: { scope: OPERATE },
  widget_apply_edits: { scope: OPERATE },
  widget_delete: { scope: OPERATE },

  // A write to the host of a repository is a permission of its own, as in T3 Code.
  forge_act: { scope: SOURCE_CONTROL },
  forge_issue_create: { scope: SOURCE_CONTROL },

  session_files: { scope: FILES },
  review_snapshot: { scope: FILES },
  review_image: { scope: FILES },
  review_prompt: { scope: OPERATE },
};

/** Calls this device answers without the computer. */
export const LOCAL = new Set([
  "subscribe",
  "version",
  "show_thread",
  "system_accent",
  "dictation_available",
  "project_clones",
  "review_checkouts",
  "keybindings",
  "environment_device_name",
  "open_link",
  "open_terminal_link",
  "first_paint",
  "mark",
  "finish_bench",
  "plugin:event|listen",
  "plugin:event|unlisten",
  "plugin:event|emit",
  "plugin:event|emit_to",
]);

/** Named here so a test can prove each stays on the computer; any other unlisted call is refused the same way. */
export const NEVER = [
  "open_cli_session",
  "close_session",
  "pop_out",
  "quit",
  "working",
  "layout",
  "save_layout",
  "set_keybinding",
  "set_badge",
  "set_app_icon",
  "notify",
  "take_opened",
  "snapshot_windows",
  "snapshot_window",
  "media_capture",
  "media_permissions",
  "dictation_start",
  "voice_status",
  "browser_open",
  "mcp_app_document",
  "add_project",
  "project_pick_folder",
  "provider_auth_command",
  "provider_copilot_sign_out",
  "provider_change",
  "settings_view",
  "set_setting",
  "add_mcp_server",
  "update_install",
  "environment_run",
  "worktree_remove",
  "review_commit",
  "review_stage_file",
  "review_discard_file",
  "review_apply_hunk",
  "write_text_file",
  "read_text_file",
  "save_editor_draft",
  "forge_settings",
  "forge_settings_save",
  "forge_watch",
  "start_triage",
  "launch",
];

export type Route = { kind: "remote"; scope: string } | { kind: "local" } | { kind: "never" };

export function routeOf(command: string): Route {
  const remote = REMOTE[command];
  if (remote) return { kind: "remote", scope: remote.scope };
  if (LOCAL.has(command)) return { kind: "local" };
  return { kind: "never" };
}

export function refusal(command: string) {
  return new TransportError(
    "local_only",
    `This works only on the computer (${command.replace(/^plugin:/, "")}). Open Agent there to do it.`,
  );
}

/** How long a sent prompt keeps the composer busy while it waits for the turn to show. */
const TURN_SHOWS_MS = 3000;
/** How long a read waits for a first connection before it serves what was saved. */
const SETTLE_MS = 8000;
/** How long the computer's answer on which sessions are private holds before a kept list asks again. */
const PRIVACY_MS = 5000;

export type MobileIpcOptions = {
  transport: Transport;
  offline: Offline;
  /** Enter sends, as the device's keyboard setting says (MOB-05); the computer's setting is not this device's. */
  enterSends?: () => boolean;
  /** Opens a web link outside the app. */
  openUrl?: (url: string) => void;
};

export type MobileIpc = ReturnType<typeof createMobileIpc>;

export function createMobileIpc(options: MobileIpcOptions) {
  const { transport, offline } = options;
  const openUrl = options.openUrl ?? ((url: string) => void window.open(url, "_blank", "noopener,noreferrer"));

  // Callbacks as `@tauri-apps/api`'s Channel registers them, and each channel's next message index.
  const callbacks = new Map<number, (message: unknown) => void>();
  const indexes = new Map<number, number>();
  let nextCallback = 1;
  let updatesChannel: number | null = null;
  let listenId = 1;

  /** When each read was last served from what this device kept, by command and arguments. */
  const stale = new Map<string, number>();
  const staleWatchers = new Set<() => void>();
  const lastKept = new Map<string, string>();
  const waitingTurn = new Set<string>();
  /** Sessions whose server forbids keeping their data on a device: nothing of theirs is written here. */
  const privateSessions = new Set<string>();
  const privacyWatchers = new Set<() => void>();
  /** Sessions this device knows are not private: only theirs may wait here, in the queue, a draft or a file. */
  const publicSessions = new Set<string>();
  /** Each listed session's row as the computer last gave it: what an offline filing is made against. */
  const rows = new Map<string, Row>();
  /** What the computer answered for a filing that waited here, for an undo pressed after it went. */
  const landed = new Map<string, Filed[]>();
  /** How many filings the computer made for this device: a list asked for before the last one may not have it yet. */
  let filingsMade = 0;
  /** The computer's session list as last asked for privacy, and when; a new connection asks again. */
  let privacyCheck: Promise<void> | null = null;
  let privacyCheckedAt = 0;

  function post(channel: number, message: unknown) {
    const index = indexes.get(channel) ?? 0;
    indexes.set(channel, index + 1);
    callbacks.get(channel)?.({ index, message });
  }

  function markStale(key: string, at: number | null) {
    const before = stale.get(key);
    if (at === null) stale.delete(key);
    else stale.set(key, at);
    if (before !== (at ?? undefined)) for (const watcher of staleWatchers) watcher();
  }

  const online = () => transport.connection.state === "online";
  const me = () => {
    const known = transport.known;
    if (!known) throw new TransportError("unpaired", "This device is not paired with a computer.", 401);
    return known;
  };
  const host = () => me().host.id;

  function needScope(scope: string) {
    const known = me();
    if (!known.client.scopes.includes(scope))
      throw new TransportError("scope", messageFor("scope", 403, scope), 403, scope);
  }

  /** Refuses here, without a request, what the pairing does not allow or the computer does not offer. */
  function need(command: string, scope: string) {
    needScope(scope);
    if (!offers(me(), command)) throw notOffered(command);
  }

  function notOffered(command: string) {
    const name = transport.known?.host.name ?? "The computer";
    return new TransportError(
      "unknown_method",
      `${name} does not offer this to a paired device (${command}). Do it in Agent on the computer.`,
      404,
    );
  }

  function offlineError() {
    const name = transport.known?.host.name ?? "the computer";
    return new TransportError("network", `No connection to ${name}. Try again when it is back.`);
  }

  const isPrivate = (id: string) => privateSessions.has(id);
  const privateAttachments = () => !!transport.known?.host.features?.includes(PRIVATE_ATTACHMENTS);
  /** Whether this device may keep data of session `id`: only of one it knows is not private. */
  const mayKeep = (id: string) => publicSessions.has(id) && !privateSessions.has(id);

  /** Learns from a list this device kept: only sessions that are not private were ever written to it. */
  function learnKept(method: string, value: unknown) {
    if (method === "sessions") learnSessions(value);
    if (method === "sidebar")
      for (const group of (value as Listing).groups) for (const row of group.rows) publicSessions.add(row.id);
  }

  /** Learns from the computer's session list which sessions are private and which are not. */
  function learnSessions(value: unknown) {
    if (!Array.isArray(value)) return;
    for (const info of value as { id: string; command?: string[] }[]) {
      if (privateCommand(info.command)) learnPrivate(info.id);
      else publicSessions.add(info.id);
    }
  }

  /** Asks the computer which sessions are private, at most once in PRIVACY_MS and again on each new connection. */
  function checkPrivacy() {
    if (privacyCheck && Date.now() - privacyCheckedAt < PRIVACY_MS) return privacyCheck;
    privacyCheckedAt = Date.now();
    privacyCheck = transport.call("sessions", {}).then(learnSessions, (error: unknown) => {
      privacyCheck = null;
      throw error;
    });
    return privacyCheck;
  }

  /** Takes session `id` as private: forgets what this device kept of it before it knew, and keeps nothing more. */
  function learnPrivate(id: string) {
    if (privateSessions.has(id)) return;
    privateSessions.add(id);
    for (const watcher of privacyWatchers) watcher();
    void forgetPrivate(id).catch(() => {});
  }

  async function forgetPrivate(id: string) {
    const known = transport.known;
    if (!known) return;
    const hostId = known.host.id;
    const store = offline.store;
    publicSessions.delete(id);
    await store.delete(`records/${hostId}/${id}`);
    for (const item of await offline.queued(hostId)) if (item.session === id) await offline.remove(item.key);
    if (await offline.filing(hostId, id)) await offline.dropFiling(hostId, id);
    const draft = await offline.draft(hostId, id);
    if (draft) {
      await offline.dropDraft(hostId, id);
      await offline.forgetBlobs([...draft.paths, ...draft.previousPaths], hostId);
    }
    // Any kept answer that names the session goes: its own reads, and lists kept before this device knew. A list
    // kept since, without the session, stays.
    const quoted = JSON.stringify(id);
    const names = (key: string, text: string | undefined) => key.includes(quoted) || !!text?.includes(quoted);
    for (const key of await store.keys(`cache/${hostId}/`)) {
      if (names(key, JSON.stringify((await store.get(key))?.value))) await store.delete(key);
    }
    // Deleting the entry being visited is safe while iterating a Map, and nothing here awaits.
    for (const [key, text] of lastKept) if (names(key, text)) lastKept.delete(key);
    markStale(`session_records:${argsKey({ id })}`, null);
  }

  /** What of `value` may be written to this device: nothing of a private session. Undefined keeps nothing. */
  function scrub(method: string, args: Args, value: unknown): unknown {
    const session = sessionOf(args);
    if (session && isPrivate(session)) return undefined;
    const hidden = (id: unknown) => typeof id === "string" && isPrivate(id);
    switch (method) {
      case "sessions":
        return (value as { id: string; command?: string[] }[]).filter(
          (info) => !hidden(info.id) && !privateCommand(info.command),
        );
      case "sidebar": {
        const listing = value as {
          groups: { rows: { id: string }[] }[];
          notices: { id: string }[];
          awaiting?: string[];
        };
        return {
          ...listing,
          groups: listing.groups.map((group) => ({ ...group, rows: group.rows.filter((row) => !hidden(row.id)) })),
          notices: listing.notices.filter((notice) => !hidden(notice.id)),
          awaiting: listing.awaiting?.filter((id) => !hidden(id)) ?? [],
        };
      }
      case "activity":
        return (value as { session?: string }[]).filter((entry) => !hidden(entry.session));
      case "widgets_list": {
        const list = value as { widgets?: { threadId?: string }[] };
        return Array.isArray(list?.widgets)
          ? { ...list, widgets: list.widgets.filter((widget) => !hidden(widget.threadId)) }
          : value;
      }
      case "usage_limits": {
        const limits = value as { groups?: { session?: string }[] };
        return Array.isArray(limits?.groups)
          ? { ...limits, groups: limits.groups.filter((group) => !hidden(group.session)) }
          : value;
      }
      default:
        return value;
    }
  }

  function privateError(what: "queue" | "attachment" | "filing" | "unknown") {
    return new TransportError("private", PRIVATE_MESSAGES[what]);
  }

  /** Keeps a read for offline use once it holds no private session's data; a list waits for fresh privacy. */
  async function keepRead(method: string, args: Args, value: unknown) {
    const asked = filingsMade;
    if (LISTS.includes(method) && method !== "sessions") await checkPrivacy();
    if (method === "sidebar" && asked !== filingsMade) return;
    const kept = scrub(method, args, value);
    if (kept !== undefined) keep(method, args, kept);
  }

  /** Resolves once the first connection attempt ends either way, or after `ms`. */
  function settled(ms = SETTLE_MS) {
    const done = () => {
      const state = transport.connection.state;
      return state === "online" || state === "offline" || state === "unpaired";
    };
    if (done()) return Promise.resolve();
    return new Promise<void>((resolve) => {
      const timer = setTimeout(finish, ms);
      const stop = transport.watch(() => {
        if (done()) finish();
      });
      function finish() {
        clearTimeout(timer);
        stop();
        resolve();
      }
    });
  }

  function keep(method: string, args: Args, value: unknown) {
    const key = `${method}:${argsKey(args)}`;
    if (method !== "session_records") {
      let text: string;
      try {
        text = JSON.stringify(value);
      } catch {
        return;
      }
      if (lastKept.get(key) === text) return;
      lastKept.set(key, text);
    }
    void offline.keep(host(), method, args, value).catch(() => {});
  }

  /** A read: from the computer when it answers, otherwise what it answered last time, marked stale. */
  async function read(method: string, args: Args, remote: Remote) {
    const cacheable = !!remote.cache?.(args);
    const key = `${method}:${argsKey(args)}`;
    if (cacheable && !online()) {
      await settled();
      if (!online()) {
        const cached = await offline.cached(host(), method, args);
        if (cached) {
          markStale(key, cached.at);
          learnKept(method, cached.value);
          return cached.value;
        }
        if (transport.connection.state === "offline") throw offlineError();
      }
    }
    const asked = filingsMade;
    try {
      const value = await transport.call(method, args);
      if (method === "sidebar" && asked !== filingsMade) return read(method, args, remote);
      if (method === "sessions") {
        learnSessions(value);
        privacyCheckedAt = Date.now();
        privacyCheck = Promise.resolve();
      }
      if (cacheable) {
        markStale(key, null);
        void keepRead(method, args, value).catch(() => {});
      }
      return value;
    } catch (error) {
      if (!cacheable || !isNetworkError(error)) throw error;
      const cached = await offline.cached(host(), method, args);
      if (!cached) throw error;
      markStale(key, cached.at);
      learnKept(method, cached.value);
      return cached.value;
    }
  }

  /** The computer's paths for `paths` of session `session`, sending the bytes of those only this device holds. */
  async function remotePaths(paths: string[], session: string) {
    const out: string[] = [];
    for (const path of paths) {
      if (!isOfflinePath(path)) {
        out.push(path);
        continue;
      }
      const done = await offline.uploaded(host(), path);
      if (done) {
        out.push(done);
        continue;
      }
      const blob = await offline.blob(path);
      if (!blob) {
        throw new TransportError(
          "missing",
          `${offlineName(path)} is no longer on this device. Remove it and attach it again.`,
        );
      }
      const remote = await upload(blob, offlineName(path), session, path);
      await offline.setUploaded(host(), path, remote);
      out.push(remote);
    }
    return out;
  }

  /**
   * Sends a file for `session`: in pieces where the computer takes them, so a lost connection or a restart resumes
   * the file instead of sending it again. The upload of an offline file `path` is remembered with it; `started`
   * hears the upload of a file that has no offline path yet.
   */
  async function upload(blob: Blob, name: string, session: string, path?: string, started?: (id: string) => void) {
    if (!transport.known?.host.features?.includes(RESUMABLE_UPLOADS)) return transport.upload(blob, name, session);
    const hostId = host();
    const resume = path ? await offline.uploading(hostId, path) : undefined;
    return transport.uploadInPieces(blob, name, session, {
      resume,
      started: async (id) => {
        started?.(id);
        if (path) await offline.setUploading(hostId, path, id);
      },
    });
  }

  const eventType = (update: Update) => (update.record.event as { type?: string }).type;

  /** Resolves when session `id` shows its turn, or after `ms`: until then the composer stays busy. */
  function turnShows(id: string, ms = TURN_SHOWS_MS) {
    return new Promise<void>((resolve) => {
      const timer = setTimeout(finish, ms);
      const stop = transport.on("updates", (updates) => {
        const types = new Set(["turn_start", "turn_end", "replay"]);
        if (updates.some((update) => update.session === id && types.has(eventType(update) ?? ""))) finish();
      });
      function finish() {
        clearTimeout(timer);
        stop();
        resolve();
      }
    });
  }

  async function sendPrompt(args: Args) {
    needScope(OPERATE);
    const id = String(args.id);
    const text = String(args.text ?? "");
    const attachments = (args.attachments as string[] | undefined) ?? [];
    const key = randomId();
    const queue = async () => {
      if (isPrivate(id)) throw privateError("queue");
      if (!mayKeep(id)) throw privateError("unknown");
      await offline.enqueue(host(), id, text, attachments, key);
      return "queued";
    };
    if (!online()) return queue();
    let paths: string[];
    try {
      paths = await remotePaths(attachments, id);
    } catch (error) {
      if (isNetworkError(error)) return queue();
      throw error;
    }
    const shows = turnShows(id);
    try {
      const result = await transport.call("send_prompt", { id, text, attachments: paths, key });
      await shows;
      return result;
    } catch (error) {
      // Lost on the way or the session is still busy: the queue sends it again, and `key` keeps it to one message.
      // A private session's message is never kept: the composer gets it back with the reason.
      if (!mayKeep(id)) {
        if (isNetworkError(error)) throw privateError(isPrivate(id) ? "queue" : "unknown");
        throw error;
      }
      if (isNetworkError(error) || (error instanceof TransportError && error.code === "busy")) {
        // With a time to ask again no turn has to end first: the flush the queue starts asks by the clock.
        if (error instanceof TransportError && error.code === "busy" && !error.retryAfter) waitingTurn.add(id);
        return queue();
      }
      throw error;
    }
  }

  /** Sends a draft written offline. False when the computer's draft changed meanwhile: the draft keeps both. */
  async function flushDraft(draft: LocalDraft, force = false) {
    const paths = await remotePaths(draft.paths, draft.session);
    const previousPaths = draft.previousPaths.filter((path) => !isOfflinePath(path));
    const check = {
      previous: draft.interrupted?.previous ?? draft.previous,
      previousAttachments: previousPaths,
      ...(draft.interrupted && { fresh: { previous: false, value: false } }),
    };
    try {
      await transport.call("save_draft", {
        id: draft.session,
        draft: draft.text,
        attachments: paths,
        ...(force ? {} : check),
      });
    } catch (error) {
      if (error instanceof TransportError && !error.network && !force && /changed/i.test(error.message)) {
        await offline.markDraftConflict(draft, error.message);
        return false;
      }
      if (error instanceof TransportError && error.code === "not_found") {
        await offline.dropDraft(draft.host, draft.session);
        return true;
      }
      throw error;
    }
    const latest = await offline.draft(draft.host, draft.session);
    // Typed again while it was on its way: that newer draft goes next time.
    if (latest && latest.at === draft.at) await offline.dropDraft(draft.host, draft.session);
    return true;
  }

  async function saveDraft(args: Args) {
    needScope(OPERATE);
    const local = {
      host: host(),
      session: String(args.id),
      text: String(args.draft ?? ""),
      paths: (args.attachments as string[] | undefined) ?? [],
      previous: String(args.previous ?? ""),
      previousPaths: (args.previousAttachments as string[] | undefined) ?? [],
    };
    if (!mayKeep(local.session)) {
      // Kept nowhere on this device: offline it stays only in the open composer.
      if (!online()) return null;
      try {
        await transport.call("save_draft", args);
      } catch (error) {
        if (!isNetworkError(error)) throw error;
      }
      return null;
    }
    const fresh = args.fresh as { previous: boolean; value: boolean } | undefined;
    const plainText =
      fresh?.previous === false && fresh.value === false && !local.paths.length && !local.previousPaths.length;
    if (!online()) {
      await offline.keepDraft(local, plainText);
      return null;
    }
    const pending = await offline.draft(local.host, local.session);
    try {
      if (pending) {
        const kept = await offline.keepDraft(local, plainText);
        if (!kept.conflict) await flushDraft(kept);
        return null;
      }
      const paths = await remotePaths(local.paths, local.session);
      const previousPaths = await Promise.all(
        local.previousPaths.map(async (path) =>
          isOfflinePath(path) ? ((await offline.uploaded(local.host, path)) ?? path) : path,
        ),
      );
      await transport.call("save_draft", { ...args, attachments: paths, previousAttachments: previousPaths });
      return null;
    } catch (error) {
      if (!isNetworkError(error)) throw error;
      // A pending edit was already kept before trying it. Only a save actually sent from empty can be
      // the previous text of a later clear. An edit made entirely offline never counts.
      if (!pending && mayKeep(local.session)) {
        const interrupted = plainText && args.previous === "" && local.text ? { previous: "" } : undefined;
        await offline.keepDraft({ ...local, interrupted });
      }
      // Kept while a flush was running, this edit started none of its own.
      retryFlush();
      return null;
    }
  }

  /**
   * Takes in what the computer just filed for this device, before the list is read again: the next change is made
   * against that, also when the connection goes now and the kept lists are all there is to read.
   */
  async function learnFiled(made: (Pick<Filing, "session" | "section" | "archived"> & { version?: string })[]) {
    filingsMade += 1;
    // An older computer does not say the version.
    const known = made.filter((each) => each.version);
    if (!known.length) return;
    for (const { session, section, archived, version } of known) {
      const row = rows.get(session);
      if (row) rows.set(session, { ...row, section: section ?? row.section, archived, version: version! });
    }
    await offline
      .reviseKept<Listing>(host(), "sidebar", (listing) => filedListing(listing, known))
      .catch((error: unknown) => console.warn("The kept lists were not changed", error));
    for (const key of lastKept.keys()) if (key.startsWith("sidebar:")) lastKept.delete(key);
  }

  async function fileOnComputer(args: {
    ids: string[];
    section: Section | null;
    archived: boolean;
    key: string;
    seen?: Record<string, string>;
  }) {
    const filed = await transport.call<Filed[]>("file_sessions", args);
    // Side conversations that went along keep their own section.
    const section = (was: Filed) => (args.ids.includes(was.id) ? args.section : null);
    await learnFiled(
      filed.map((was) => ({ session: was.id, section: section(was), archived: args.archived, version: was.version })),
    );
    return filed;
  }

  async function restoreOnComputer(filed: Filed[]) {
    const now = await transport.call<Record<string, string> | null>("restore_sessions", { filed });
    await learnFiled(
      filed.map(({ id, section, archived }) => ({ session: id, section, archived, version: now?.[id] })),
    );
  }

  /** Keeps a filing until the computer answers, and says how the session showed before, for Undo. */
  async function keepFiling(id: string, section: Section | null, archived: boolean, key?: string, row = rows.get(id)) {
    const old = await offline.filing(host(), id);
    // A list kept before the computer said versions tells nothing to compare with.
    const seen = old?.seen ?? row?.version;
    const from = old?.from ?? (row && { section: row.section, archived: row.archived });
    if (!from || !seen) throw offlineError();
    if (!mayKeep(id)) throw privateError(isPrivate(id) ? "filing" : "unknown");
    const before = { section: old?.section ?? from.section, archived: old?.archived ?? from.archived };
    const target = section ?? before.section;
    const next = { section: target === from.section ? null : target, archived };
    const sent = old?.sent ?? (key ? { key, ...next } : undefined);
    // Back where the computer has it, and never sent: nothing is left to say.
    if (!sent && !next.section && archived === from.archived) await offline.dropFiling(host(), id);
    else await offline.keepFiling({ host: host(), session: id, ...next, from, seen, at: Date.now(), sent });
    return { id, ...before, times: null, after: QUEUED, version: seen };
  }

  /** Files sessions on the computer, or here until it can be reached: the last change of a session waits. */
  async function fileSessions(args: Args) {
    const { ids, section, archived } = args as { ids: string[]; section: Section | null; archived: boolean };
    let key: string | undefined;
    let shown = rows;
    if (online()) {
      // What still waits here was made before this.
      await flush();
      const waiting = await Promise.all(ids.map((id) => offline.filing(host(), id)));
      if (online() && !waiting.some(Boolean)) {
        key = randomId();
        // The computer's list can show the change before its answer is lost: Undo goes back to how it was.
        shown = new Map(rows);
        try {
          const filed = await fileOnComputer({ ids, section, archived, key });
          for (const id of ids) landed.delete(id);
          return filed;
        } catch (error) {
          if (!isNetworkError(error)) throw error;
        }
      }
    }
    const filed: Filed[] = [];
    for (const id of ids) {
      landed.delete(id);
      filed.push(await keepFiling(id, section, archived, key, shown.get(id)));
    }
    return filed;
  }

  /** Undoes a filing: on this device while it still waits here, otherwise on the computer. */
  async function restoreSessions(args: Args) {
    const sent: Filed[] = [];
    for (const was of args.filed as Filed[]) {
      if (was.after !== QUEUED) {
        sent.push(was);
        continue;
      }
      // On its way right now: its answer says how to undo it.
      if (online()) await flush();
      if (await offline.filing(host(), was.id)) {
        await keepFiling(was.id, was.section, was.archived);
        continue;
      }
      const answer = landed.get(was.id);
      if (!answer) throw new TransportError("refused", "The thread changed since. Nothing was undone.");
      sent.push(...answer);
    }
    if (!sent.length) return null;
    if (!online() && transport.connection.state === "offline") throw offlineError();
    await restoreOnComputer(sent);
    return null;
  }

  /** The list with what waits here already done: the user's change shows at once, marked by the page as pending. */
  async function withFilings(listing: Listing, archive: boolean) {
    for (const row of listing.groups.flatMap((group) => group.rows)) rows.set(row.id, row);
    // An undone change that may have reached the computer shows as undone, whatever the computer has now.
    const waiting = (await offline.filings(host())).map((each) => ({
      ...each,
      section: each.section ?? each.from.section,
    }));
    const filed = filedListing(listing, waiting);
    if (archive) return filed;
    // Archived by this device since the list was kept: an undo shows it again.
    const gone = (row: Row) => row.archived && !waiting.some((each) => each.session === row.id);
    return {
      ...filed,
      groups: filed.groups.map((group) => ({ ...group, rows: group.rows.filter((row) => !gone(row)) })),
    };
  }

  async function saveAttachment(args: unknown, options?: Options) {
    needScope(OPERATE);
    const headers = new Headers(options?.headers);
    const owner = headers.get("agent-session") ?? undefined;
    // A private session's file goes only to a computer that keeps it in memory, and never waits on this device.
    if (owner && isPrivate(owner) && !privateAttachments()) throw privateError("attachment");
    const encoded = headers.get("name-base64");
    const name = encoded ? new TextDecoder().decode(new Uint8Array(bytesOfBase64(encoded))) : "file";
    const file = (args as { file?: File }).file;
    const blob = file instanceof Blob ? file : new Blob([args as ArrayBuffer], { type: mimeOf(name) });
    // The computer takes a file only for a session it names.
    if (!owner) throw new TransportError("invalid", "A file is sent for a thread. Open the thread, then attach it.");
    let begun: string | undefined;
    if (online()) {
      try {
        return await upload(blob, name, owner, undefined, (id) => (begun = id));
      } catch (error) {
        if (!isNetworkError(error)) throw error;
        if (!mayKeep(owner)) throw privateError(isPrivate(owner) ? "attachment" : "unknown");
      }
    }
    if (!mayKeep(owner)) throw privateError(isPrivate(owner) ? "attachment" : "unknown");
    const path = await offline.keepBlob(blob, name);
    // What already arrived stays there: sending the message resumes the file.
    if (begun) await offline.setUploading(host(), path, begun);
    return path;
  }

  async function records(args: Args) {
    const id = String(args.id);
    const key = `session_records:${argsKey({ id })}`;
    type Transcript = {
      records: { event: unknown }[];
      draft: string;
      draft_attachments: string[];
      enter_sends: boolean;
      working: boolean;
      /** The computer's name for exactly these records. */
      known?: string;
      /** Only the last turns came. */
      turns_from?: number;
    };
    let transcript: Transcript;
    const fromCache = async (error: unknown) => {
      if (isPrivate(id) || args.fresh) throw error;
      const cached = await offline.cached<Transcript>(host(), "session_records", { id });
      if (!cached) throw error;
      // Only a session known not to be private was ever kept.
      publicSessions.add(id);
      markStale(key, cached.at);
      // What was running then may have ended: offline nothing shows as working.
      return { ...cached.value, working: false };
    };
    /** The computer's transcript, without sending again what the copy here already has. */
    const fetched = async () => {
      if (!transport.known?.host.features?.includes(KNOWN_RECORDS))
        return transport.call<Transcript>("session_records", { id });
      // Chrome can lose a large value it kept, and then every read of it fails: the whole transcript replaces it.
      const kept = (await offline.cached<Transcript>(host(), "session_records", { id }).catch(() => undefined))?.value;
      const answer = await transport.call<Transcript & { same: number }>("session_records", {
        id,
        known: kept?.known ?? "",
        ...(args.lastTurns && transport.known.host.features.includes(LAST_TURNS) ? { last_turns: true } : {}),
      });
      return kept && answer.same ? { ...answer, records: [...kept.records, ...answer.records] } : answer;
    };
    if (!online()) await settled();
    if (!online() && transport.connection.state === "offline") transcript = await fromCache(offlineError());
    else {
      try {
        transcript = await fetched();
        markStale(key, null);
        if (transcript.records.some((record) => startedPrivate(record.event))) learnPrivate(id);
        else if (transcript.records.some((record) => isStarted(record.event))) publicSessions.add(id);
        if (mayKeep(id) && transcript.turns_from === undefined) keep("session_records", { id }, transcript);
      } catch (error) {
        if (!isNetworkError(error)) throw error;
        transcript = await fromCache(error);
      }
    }
    const draft = mayKeep(id) ? await offline.draft(host(), id) : undefined;
    return {
      ...transcript,
      ...(draft ? { draft: draft.text, draft_attachments: draft.paths } : {}),
      enter_sends: options.enterSends ? options.enterSends() : transcript.enter_sends,
    };
  }

  async function localBytes(path: string) {
    const blob = await offline.blob(path);
    if (!blob) throw new TransportError("missing", `${offlineName(path)} is no longer on this device.`);
    return blob;
  }

  async function remote(command: string, args: Args, options?: Options) {
    const rule = REMOTE[command];
    if (command === "save_attachment") return saveAttachment(args, options);
    need(command, rule.scope);
    switch (command) {
      case "send_prompt":
        return sendPrompt(args);
      case "save_draft":
        return saveDraft(args);
      case "session_records":
        return records(args);
      case "sidebar":
        return withFilings(
          (await read(command, args, rule)) as Listing,
          (args.view as { show_archived?: boolean } | undefined)?.show_archived === true,
        );
      case "file_sessions":
        return fileSessions(args);
      case "restore_sessions":
        return restoreSessions(args);
      case "drop_session": {
        if (!online() && transport.connection.state === "offline") throw offlineError();
        const now = await transport.call<Record<string, string> | null>(command, args);
        const session = String(args.dragged);
        await learnFiled([{ session, section: null, archived: false, version: now?.[session] }]);
        return null;
      }
      case "start_session": {
        const id = await transport.call<string>(command, args);
        // The command says whether its server keeps the session; a new one may wait here only if it does.
        if (privateCommand(args.command)) learnPrivate(id);
        else publicSessions.add(id);
        return id;
      }
      case "warm_session":
        // Offline there is no agent to start; `hello` starts it again (mobile-app.tsx).
        return online() ? transport.call(command, args) : null;
      case "mark_seen":
        return online() ? transport.call(command, args).catch(() => null) : null;
      case "draft_attachment": {
        const path = String(args.path);
        const offset = typeof args.offset === "number" ? args.offset : undefined;
        const end = (offset ?? 0) + 4 * 1024 * 1024;
        if (isOfflinePath(path)) {
          const blob = await localBytes(path);
          return (offset === undefined ? blob : blob.slice(offset, end)).arrayBuffer();
        }
        if (offset === undefined || transport.known?.host.features?.includes("draft-chunks"))
          return transport.call(command, args);
        // Earlier hosts return the full file and reject unknown fields.
        const bytes = await transport.call<ArrayBuffer>(command, { id: args.id, path });
        return bytes.slice(offset, end);
      }
      case "attachment_preview": {
        const path = String(args.path);
        if (!isOfflinePath(path)) return transport.call(command, args);
        const blob = await offline.blob(path);
        return blob && blob.type.startsWith("image/") ? dataUrl(blob) : null;
      }
      case "rewind_session": {
        // Earlier hosts read `files` and refuse `scope`. Both read it for these two; the other two are new.
        const { scope, ...target } = args;
        if (scope === "both" || scope === "conversation") args = { ...target, files: scope === "both" };
        else if (!offers(me(), "cancel_rewind")) throw notOffered(command);
        break;
      }
      case "forge_item": {
        // The computer refuses a commit's diff to a paired device, so the item does not offer one.
        const item = (await read(command, args, rule)) as ForgeItem;
        return { ...item, can: item.can.filter((name) => name !== "commit_diff") };
      }
      case "review_snapshot":
      case "review_image": {
        // A paired device reads the session's own checkout, so the computer takes the name of none.
        const { checkout: _own, ...rest } = args;
        args = rest;
        break;
      }
      case "forge_ci": {
        // Logs are a read; a rerun is a write the computer's own window makes.
        if ((args.action as { type?: string } | undefined)?.type !== "logs") throw refusal("forge_ci");
        return transport.call(command, args);
      }
    }
    if (rule.cache) return read(command, args, rule);
    if (!online() && transport.connection.state === "offline") throw offlineError();
    return transport.call(command, args);
  }

  function local(command: string, args: Args) {
    switch (command) {
      case "subscribe":
        updatesChannel = (args.channel as ChannelRef | undefined)?.id ?? null;
        return null;
      case "version":
        return transport.known?.host.version ?? "";
      case "system_accent":
      case "environment_device_name":
        return null;
      case "dictation_available":
        return false;
      case "project_clones":
      case "review_checkouts":
        return [];
      case "keybindings":
        return {};
      case "open_link":
      case "open_terminal_link": {
        const url = String(args.url ?? "");
        if (!/^(https?:|mailto:)/i.test(url)) {
          throw new TransportError("local_only", "Files open on the computer. Open this link in Agent there.");
        }
        openUrl(url);
        return null;
      }
      case "plugin:event|listen":
        return listenId++;
      default:
        // show_thread, first_paint, mark, finish_bench, unlisten and emit change nothing on this device.
        return null;
    }
  }

  async function invoke(command: string, args: unknown = {}, options?: Options): Promise<unknown> {
    const route = routeOf(command);
    if (route.kind === "never") throw refusal(command);
    if (route.kind === "local") return local(command, (args ?? {}) as Args);
    return remote(command, (args ?? {}) as Args, options);
  }

  // Live records reach the session views through the channel `subscribe` registered.
  transport.on("updates", (updates) => {
    // Privacy first: whatever the views do with these records must already know it.
    for (const update of updates) if (startedPrivate(update.record.event)) learnPrivate(update.session);
    if (updatesChannel !== null) post(updatesChannel, updates);
    for (const update of updates) {
      if (waitingTurn.has(update.session) && eventType(update) === "turn_end") {
        waitingTurn.delete(update.session);
        void flush();
      }
    }
  });
  // A new connection may come with sessions started meanwhile: the next kept list asks again.
  transport.on("hello", () => {
    privacyCheck = null;
  });
  let flushing: Promise<void> | null = null;
  let again = false;
  let retry: ReturnType<typeof setTimeout> | undefined;

  /** A call was lost while the stream still stands, so no new connection will send the queue: try again soon. */
  function retryFlush(ms = FLUSH_RETRY_MS) {
    clearTimeout(retry);
    retry = setTimeout(() => void flush(), ms);
  }

  /**
   * Tells the computer what was filed here offline. It leaves out a session that changed since it was seen: the newer
   * change stays, and the waiting one is dropped, as in T3 Code. False once the connection is gone.
   */
  async function flushFilings(hostId: string) {
    for (const { session } of await offline.filings(hostId)) {
      if (!online()) return false;
      // Read again: an undo or another tab may have changed or dropped it.
      const filing = await offline.filing(hostId, session);
      if (!filing) continue;
      if (isPrivate(session)) {
        await offline.dropFiling(hostId, session);
        continue;
      }
      const { section, archived, seen, from } = filing;
      const sent = filing.sent ?? { key: randomId(), section, archived };
      if (!filing.sent) await offline.keepFiling({ ...filing, sent });
      try {
        let answer = await fileOnComputer({ ids: [session], ...sent, seen: { [session]: seen } });
        // Changed here after it was sent: undone, or filed elsewhere. The undo is refused after a newer change.
        if (answer.length && (section !== sent.section || archived !== sent.archived)) {
          await restoreOnComputer(answer);
          answer = [];
          if (section || archived !== from.archived) {
            // Should the connection go now, this is the only change left to make.
            const next = { key: randomId(), section, archived };
            if ((await offline.filing(hostId, session))?.at === filing.at)
              await offline.keepFiling({ ...filing, sent: next });
            answer = await fileOnComputer({ ids: [session], ...next, seen: { [session]: seen } });
          }
        }
        if (answer.length) landed.set(session, answer);
      } catch (error) {
        if (isNetworkError(error)) {
          retryFlush();
          return false;
        }
        // Refused, or the session is gone: nothing is left to wait for.
        console.warn("A queued change was refused", error);
      }
      // A change made meanwhile goes in the next round.
      if ((await offline.filing(hostId, session))?.at === filing.at) await offline.dropFiling(hostId, session);
      else again = true;
    }
    return true;
  }

  /** Sends what waits for this computer: filings, then messages in order, a busy session's later; then drafts. */
  async function flushOnce() {
    const known = transport.known;
    if (!known || !online() || !known.client.scopes.includes(OPERATE)) return;
    const hostId = known.host.id;
    // First: a message starts a turn, which would count as a newer change.
    if (!(await flushFilings(hostId))) return;
    const held = new Set<string>();
    for (const item of await offline.queued(hostId)) {
      if (!online()) return;
      if (isPrivate(item.session)) {
        await offline.remove(item.key);
        continue;
      }
      if (held.has(item.session) || item.state === "failed" || waitingTurn.has(item.session)) {
        held.add(item.session);
        continue;
      }
      await offline.update({ ...item, state: "sending", problem: "" });
      try {
        const attachments = await remotePaths(item.attachments, item.session);
        await transport.call("send_prompt", { id: item.session, text: item.text, attachments, key: item.id });
        await offline.remove(item.key);
        // Its turn runs now: the session's next message waits for its end.
        waitingTurn.add(item.session);
        held.add(item.session);
      } catch (error) {
        if (isNetworkError(error)) {
          await offline.update({ ...item, state: "waiting", problem: "" });
          retryFlush();
          return;
        }
        if (error instanceof TransportError && error.code === "busy") {
          if (error.retryAfter) retryFlush(error.retryAfter * 1000);
          else waitingTurn.add(item.session);
          await offline.update({ ...item, state: "waiting", problem: "" });
        } else {
          await offline.update({ ...item, state: "failed", problem: String(error) });
        }
        held.add(item.session);
      }
    }
    for (const draft of await offline.drafts(hostId)) {
      if (!online()) return;
      if (draft.conflict) continue;
      if (isPrivate(draft.session)) {
        await offline.dropDraft(draft.host, draft.session);
        continue;
      }
      try {
        await flushDraft(draft);
      } catch (error) {
        if (isNetworkError(error)) return retryFlush();
        await offline.markDraftConflict(draft, String(error));
      }
    }
  }

  function flush(): Promise<void> {
    if (flushing) {
      again = true;
      return flushing;
    }
    flushing = (async () => {
      try {
        do {
          again = false;
          await flushOnce();
        } while (again && online());
      } catch (error) {
        console.error("The queue could not be sent", error);
      } finally {
        flushing = null;
      }
    })();
    return flushing;
  }

  let wasOnline = online();
  transport.watch(() => {
    const up = online();
    if (up && !wasOnline) {
      // A turn's end may have passed while the stream was down: the computer says `busy` again if it still runs.
      waitingTurn.clear();
      void flush();
    }
    wasOnline = up;
  });
  offline.watch(() => {
    if (online() && !flushing) void flush();
  });

  const internals = {
    invoke,
    transformCallback(callback: (message: unknown) => void, once = false) {
      const id = nextCallback++;
      callbacks.set(
        id,
        once
          ? (message) => {
              callbacks.delete(id);
              callback(message);
            }
          : callback,
      );
      return id;
    },
    unregisterCallback(id: number) {
      callbacks.delete(id);
      indexes.delete(id);
    },
    runCallback(id: number, data: unknown) {
      callbacks.get(id)?.(data);
    },
    callbacks,
    convertFileSrc(path: string) {
      return path;
    },
    metadata: { currentWindow: { label: "mobile" }, currentWebview: { windowLabel: "mobile", label: "mobile" } },
    plugins: {},
  };

  return {
    internals,
    invoke,
    flush,
    /** Whether session `id` is private: its data never stays on this device. */
    isPrivate,
    watchPrivate(watcher: () => void) {
      privacyWatchers.add(watcher);
      return () => void privacyWatchers.delete(watcher);
    },
    /** When the answer shown for `method(args)` was saved, while it is not the computer's current one. */
    staleAt(method: string, args: unknown) {
      return stale.get(`${method}:${argsKey(args)}`) ?? null;
    },
    watchStale(watcher: () => void) {
      staleWatchers.add(watcher);
      return () => void staleWatchers.delete(watcher);
    },
    /** Sends the draft this device kept over the computer's newer one, or drops it for the computer's. */
    async resolveConflict(session: string, keepMine: boolean) {
      const draft = await offline.draft(host(), session);
      if (!draft) return;
      if (!keepMine) {
        await offline.dropDraft(draft.host, session);
        return;
      }
      const { conflict: _conflict, ...rest } = draft;
      await offline.keepDraft(rest);
      const fresh = await offline.draft(draft.host, session);
      if (fresh) {
        delete fresh.conflict;
        await flushDraft(fresh, true);
      }
    },
  };
}

/** The reads that list sessions: a private session's row may be among them. */
const LISTS = ["sessions", "sidebar", "activity", "widgets_list", "usage_limits"];

export const FLUSH_RETRY_MS = 5_000;

/** What an undo entry carries while its filing waits on this device, instead of the computer's own mark. */
const QUEUED = "queued";

const RUNS = ["working", "starting", "needs_you"];

/**
 * `listing` with `filings` done: a session goes to the top of its new section, one that runs stays under Working as
 * the computer lists it, and an archived one stays in place until the computer takes it off the list.
 */
export function filedListing(
  listing: Listing,
  filings: (Pick<Filing, "session" | "section" | "archived"> & { version?: string })[],
): Listing {
  let { groups } = listing;
  for (const filing of filings) {
    const at = groups.findIndex((group) => group.rows.some((row) => row.id === filing.session));
    const old = groups[at]?.rows.find((row) => row.id === filing.session);
    if (!old) continue;
    const row = {
      ...old,
      section: filing.section ?? old.section,
      archived: filing.archived,
      version: filing.version ?? old.version,
    };
    const stays =
      row.section === old.section ||
      groups[at]!.kind.kind !== "section" ||
      old.nested ||
      (RUNS.includes(row.status) && row.section !== "pinned");
    if (stays) {
      groups = groups.map((group, index) =>
        index === at ? { ...group, rows: group.rows.map((each) => (each === old ? row : each)) } : group,
      );
      continue;
    }
    const title = row.section[0]!.toUpperCase() + row.section.slice(1);
    // Its listed child sessions go along.
    const from = groups[at]!.rows.indexOf(old);
    let end = from + 1;
    while (groups[at]!.rows[end]?.nested) end += 1;
    const moved = [row, ...groups[at]!.rows.slice(from + 1, end)];
    groups = groups.map((group, index) =>
      index === at ? { ...group, rows: [...group.rows.slice(0, from), ...group.rows.slice(end)] } : group,
    );
    const target = groups.find((group) => group.kind.kind === "section" && group.kind.section === row.section);
    if (target) {
      groups = groups.map((group) => (group === target ? { ...group, rows: [...moved, ...group.rows] } : group));
    } else {
      const order = (group: Listing["groups"][number]) => SECTIONS.indexOf(group.title);
      groups = [...groups, { title, kind: { kind: "section" as const, section: row.section }, rows: moved }].sort(
        (a, b) => order(a) - order(b),
      );
    }
  }
  return { ...listing, groups: groups.filter((group) => group.rows.length || listing.groups.includes(group)) };
}

/** The list's groups in the computer's order; Drafts, not a section, stays first. */
const SECTIONS = ["Drafts", "Pinned", "Working", "Active", "Settled", "Snoozed", "Archived"];

const PRIVATE_MESSAGES = {
  queue:
    "This is a private thread: nothing of it is kept on this device, so a message cannot wait for the connection. Send it once the computer is connected.",
  attachment:
    "Attachments are off in this private thread: the computer does not promise to keep the file only in memory, and this device keeps nothing of it.",
  filing:
    "Nothing of a private thread is kept on this device, so this change cannot wait for the connection. Make it once the computer is connected.",
  unknown:
    "This device cannot tell yet whether this thread is private, so nothing of it waits here. Send it once the computer is connected.",
};

/** A session the computer runs through `agent serve --no-session`: as `attach::private_command` decides. */
export function privateCommand(command: unknown) {
  if (!Array.isArray(command) || command[1] !== "serve") return false;
  const args = command.slice(2);
  const end = args.indexOf("--");
  return (end === -1 ? args : args.slice(0, end)).includes("--no-session");
}

/** Any `started` record: the session's server said whether it keeps the session's data. */
export function isStarted(event: unknown) {
  return (event as { type?: string } | null)?.type === "started";
}

/** The `started` record of a private session: its server forbids keeping the session's data. */
export function startedPrivate(event: unknown) {
  const started = event as { type?: string; private?: boolean } | null;
  return started?.type === "started" && started.private === true;
}

/** The session a call names: `id`, `session`, or a forge scope's `session`. */
export function sessionOf(args: Args): string | null {
  for (const value of [args.id, args.session, (args.scope as { session?: unknown } | undefined)?.session]) {
    if (typeof value === "string" && value) return value;
  }
  return null;
}

/** Installs `mobile` as the page's IPC, before any shared module calls `invoke`. */
export function installMobileIpc(mobile: MobileIpc, target: Record<string, unknown> = window as never) {
  target.__TAURI_INTERNALS__ = mobile.internals;
  target.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener() {} };
}

function dataUrl(blob: Blob) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(String(reader.result));
    reader.onerror = () => reject(reader.error ?? new Error("The file could not be read."));
    reader.readAsDataURL(blob);
  });
}

const TYPES: Record<string, string> = {
  png: "image/png",
  jpg: "image/jpeg",
  jpeg: "image/jpeg",
  gif: "image/gif",
  webp: "image/webp",
  heic: "image/heic",
  pdf: "application/pdf",
  txt: "text/plain",
  md: "text/markdown",
  json: "application/json",
};

export function mimeOf(name: string) {
  const extension = name.split(".").pop()?.toLowerCase() ?? "";
  return TYPES[extension] ?? "application/octet-stream";
}
