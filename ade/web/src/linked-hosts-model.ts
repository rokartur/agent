// What the linked environments view means for the owner, as words and numbers the views draw: a link's state, its
// access, pull request sharing on both sides, the weights of load balancing, the map's layout, and a linked
// session's records. Pure functions of the view, so `linked-hosts-model.test.ts` reads each case.
import type {
  Access,
  AccessOption,
  Forgotten,
  InboundView,
  InvitationView,
  LinkResult,
  LinkView,
  LinkedHostsView,
  Outcome,
  Pr,
  RequestView,
} from "./linked-hosts-ipc";

export const MINUTE = 60_000;
export const HOUR = 60 * MINUTE;
export const DAY = 24 * HOUR;

export type Tone = "success" | "warning" | "danger" | "neutral";

/** Every access, from the one that may do the least. */
export const ACCESSES: readonly Access[] = ["read-only", "ask", "accept-edits", "auto", "full-access"];
/** The access the pickers open on, as T3 Code's does. */
export const DEFAULT_ACCESS: Access = "ask";

const TITLES: Record<Access, string> = {
  "read-only": "Read only",
  ask: "Supervised",
  "accept-edits": "Auto-accept edits",
  auto: "Auto",
  "full-access": "Full access",
};

const DESCRIPTIONS: Record<Access, string> = {
  "read-only": "See its sessions and read them. Start or change nothing.",
  ask: "Start sessions there and message them. Ask before commands and file changes.",
  "accept-edits": "Start sessions there; file changes need no approval, commands do.",
  auto: "Start sessions there that work without asking, within the agent's own safety checks.",
  "full-access": "Start sessions there with full access, and message or stop its other sessions too.",
};

/** What every access picker says under the choice. */
export const ACCESS_NOTE =
  "An agent never gets more access there than its own mode here. Below full access, it can change only sessions this link started, not that computer's own sessions, projects or settings.";

/** The options a picker offers: the app's, or the built-in ones before the view is read. */
export function accessOptions(options: readonly AccessOption[] | undefined): readonly AccessOption[] {
  return options?.length
    ? options
    : ACCESSES.map((access) => ({ access, title: TITLES[access], description: DESCRIPTIONS[access] }));
}

export function accessTitle(access: Access): string {
  return TITLES[access] ?? access;
}

export function accessDescription(access: Access): string {
  return DESCRIPTIONS[access] ?? "";
}

/** The rank of `access`, 0 for read only. */
export function accessRank(access: Access): number {
  return Math.max(0, ACCESSES.indexOf(access));
}

/** The tighter of two accesses. */
export function tighterAccess(first: Access, second: Access): Access {
  return accessRank(first) <= accessRank(second) ? first : second;
}

/** The width of a map line for `access`: the more a link may do, the thicker. */
export function accessWidth(access: Access): number {
  return [1, 1.5, 2, 2.5, 3.5][accessRank(access)] ?? 1;
}

/** What a link's state means for the owner, in a sentence, and its color. */
export function linkStatus(link: Pick<LinkView, "status" | "detail" | "expires_in_days">): {
  tone: Tone;
  text: string;
} {
  switch (link.status) {
    case "expired":
      return { tone: "danger", text: "Expired. Link it again with a new pairing code." };
    case "revoked":
      return {
        tone: "danger",
        text: link.detail || "Revoked on that computer. Link it again with a new pairing code.",
      };
    case "failing":
      return { tone: "danger", text: link.detail || "Its last call failed." };
    case "unreachable":
      return { tone: "neutral", text: link.detail || "Not answering right now." };
    case "unchecked":
      return { tone: "neutral", text: "Not checked yet." };
    case "reachable": {
      const days = link.expires_in_days;
      if (days === null || days === undefined) return { tone: "success", text: "Reachable" };
      return { tone: "warning", text: `Expires in ${days} ${days === 1 ? "day" : "days"}. Link it again to renew.` };
    }
  }
}

/** A link that cannot be used until it is made again. */
export function ended(link: Pick<LinkView, "status">): boolean {
  return link.status === "expired" || link.status === "revoked";
}

/** How long ago `at` was, in words. */
export function since(at: number, now: number): string {
  const gone = now - at;
  if (!at || gone < MINUTE) return "just now";
  if (gone < HOUR) return plural(Math.floor(gone / MINUTE), "minute") + " ago";
  if (gone < DAY) return plural(Math.floor(gone / HOUR), "hour") + " ago";
  return plural(Math.floor(gone / DAY), "day") + " ago";
}

/** How long until `at`, in words; "now" once it passed. */
export function until(at: number, now: number): string {
  const left = at - now;
  if (left <= 0) return "now";
  if (left < HOUR) return "in " + plural(Math.max(1, Math.ceil(left / MINUTE)), "minute");
  if (left < DAY) return "in " + plural(Math.ceil(left / HOUR), "hour");
  return "in " + plural(Math.ceil(left / DAY), "day");
}

function plural(count: number, unit: string): string {
  return `${count} ${unit}${count === 1 ? "" : "s"}`;
}

/** A computer linked to this one, in a line: its access, when it was last used and when it ends unused. */
export function inboundStatus(inbound: InboundView, now: number): string {
  const used =
    inbound.used > inbound.created ? `Last used ${since(inbound.used, now)}` : `Linked ${since(inbound.created, now)}`;
  const started = inbound.started ? ` · ${plural(inbound.started, "session")} started here` : "";
  return `${accessTitle(inbound.access)} · ${used}${started} · ends ${until(inbound.expires, now)} unless used`;
}

/** An invitation's time left, for its row. */
export function invitationLeft(invitation: Pick<InvitationView, "expires">, now: number): string {
  return invitation.expires > now ? `Expires ${until(invitation.expires, now)}` : "Expired";
}

/** The four load balancing weights, as T3 Code names them. */
export const WEIGHTS = [
  { value: 100, label: "Prefer" },
  { value: 50, label: "Normal" },
  { value: 25, label: "Less often" },
  { value: 0, label: "Manual only" },
] as const;

/** A stored weight as one of the four. */
export function foldWeight(weight: number | undefined): number {
  if (weight === undefined || weight === 50) return 50;
  if (weight <= 0) return 0;
  return weight < 50 ? 25 : 100;
}

export function weightTitle(weight: number | undefined): string {
  const folded = foldWeight(weight);
  return WEIGHTS.find((entry) => entry.value === folded)?.label ?? "Normal";
}

/** Load balancing in a line: off, or the computers that do not weigh as the rest. */
export function weightSummary(view: Pick<LinkedHostsView, "balancing" | "local_weight" | "links">): string {
  if (!view.balancing) return "Off";
  const parts = [
    { label: "This computer", weight: view.local_weight },
    ...view.links.filter((link) => !ended(link)).map((link) => ({ label: link.label, weight: link.weight })),
  ]
    .filter((entry) => foldWeight(entry.weight) !== 50)
    .map((entry) => `${entry.label}: ${weightTitle(entry.weight)}`);
  return parts.length ? parts.join(" · ") : "Every computer weighs the same.";
}

/** Pull request sharing, as T3 Code names its permissions. */
export const PR_OPTIONS = [
  { value: "off", label: "Off" },
  { value: "read", label: "Read PRs" },
  { value: "act", label: "Read and act" },
] as const satisfies readonly { value: Pr; label: string }[];

export const PR_NOTE =
  "Computers you trust here can read pull request data through each other's source control access. Turn it on on both computers. Read and act may use broader permissions than the computer that owns them. Its tokens never leave it.";

export function prTitle(pr: Pr): string {
  return PR_OPTIONS.find((option) => option.value === pr)?.label ?? "Off";
}

/** The tighter of what each side allows: nothing goes through unless both allow it. */
export function prInEffect(here: Pr, there: Pr): Pr {
  const rank = (pr: Pr) => ["off", "read", "act"].indexOf(pr);
  return rank(here) <= rank(there) ? here : there;
}

/** Pull request sharing with a linked computer, both sides at once. */
export function prSharing(link: Pick<LinkView, "label" | "pr" | "remote_pr">): { tone: Tone; text: string } {
  if (link.pr === "off") return { tone: "neutral", text: "Off" };
  const effect = prInEffect(link.pr, link.remote_pr);
  if (effect === "off")
    return { tone: "warning", text: `On here. ${link.label} does not share pull requests yet: turn it on there too.` };
  if (effect === "read" && link.pr === "act")
    return { tone: "warning", text: `Reading only: ${link.label} allows reading, not acting.` };
  return {
    tone: "success",
    text: effect === "act" ? `Read and act through ${link.label}.` : `Read through ${link.label}.`,
  };
}

/** Pull request sharing in a line: the computers at each permission. */
export function prSummary(view: Pick<LinkedHostsView, "links" | "inbound">): string {
  const parts = (["read", "act"] as const).flatMap((pr) => {
    const names = [
      ...view.links.filter((link) => link.pr === pr).map((link) => link.label),
      ...view.inbound.filter((inbound) => inbound.pr === pr).map((inbound) => inbound.label),
    ];
    const unique = [...new Set(names)];
    return unique.length ? [`${prTitle(pr)}: ${unique.join(", ")}`] : [];
  });
  return parts.length ? parts.join(" · ") : "Off";
}

/** A line of "Link several…", in words. */
export function outcomeText(outcome: Outcome): string {
  switch (outcome) {
    case "linked":
      return "Linked";
    case "kept":
      return "Already linked";
    case "unreachable":
      return "Not reachable";
    case "code-refused":
      return "Code refused";
    case "wrong-environment":
      return "Another computer answered";
    case "failed":
      return "Failed";
  }
}

export function outcomeTone(outcome: Outcome): Tone {
  return outcome === "linked" || outcome === "kept" ? "success" : outcome === "unreachable" ? "neutral" : "danger";
}

/** The title of an agent's request to link a computer: the agent here asks to work there, never the other way. */
export function requestTitle(request: Pick<RequestView, "name" | "address">): string {
  const name = request.name.trim() || request.address.trim();
  return name ? `An agent asks to work on ${name}` : "An agent asks to work on another computer";
}

/** What became of a request, for its card once it was answered. */
export function requestOutcome(request: Pick<RequestView, "state" | "outcome">): string {
  if (request.state === "pending") return "";
  if (request.state === "declined") return request.outcome || "Declined. The agent was told.";
  return request.outcome || "Linked. The agent can use it now.";
}

/** A pairing code as typed: letters and digits, with or without dashes, as client access shows them. */
export function looksLikeCode(text: string): boolean {
  const code = text.replace(/[\s-]/g, "").toUpperCase();
  return /^[23456789ABCDEFGHJKLMNPQRSTUVWXYZ]{12}$/.test(code);
}

/** An address the app takes: https anywhere, plain http only to this computer or in a tailnet. A hint, not the check:
 * the app checks it again and says why it refuses one. */
export function addressProblem(text: string): string {
  const typed = text.trim();
  if (!typed) return "";
  let url: URL;
  try {
    url = new URL(typed);
  } catch {
    return "That is not an address. Enter one such as https://box.example.ts.net.";
  }
  if (url.protocol !== "https:" && url.protocol !== "http:") return "An address starts with https:// or http://.";
  if (url.username || url.password) return "An address carries no user name or password. Enter it without them.";
  if ((url.pathname !== "/" && url.pathname !== "") || url.search || url.hash)
    return "Enter the address alone, such as https://box.example.ts.net, without a path.";
  if (url.protocol === "http:" && !loopback(url.hostname) && !tailnet(url.hostname))
    return "Plain http would send the link's credentials unencrypted. Use its https address, or its Tailscale address.";
  return "";
}

/** This computer, by a name no other site can claim: `localhost`, or a loopback address. A name that only starts like
 * one, such as 127.example.com, is a name. */
function loopback(host: string): boolean {
  const bare = host.replace(/^\[|\]$/g, "").toLowerCase();
  return bare === "localhost" || bare === "::1" || ipv4(bare)?.[0] === 127;
}

/** Tailscale's 100.64.0.0/10 and fd7a:115c:a1e0::/48, or a MagicDNS name under `.ts.net`. */
function tailnet(host: string): boolean {
  const bare = host.replace(/^\[|\]$/g, "").toLowerCase();
  const v4 = ipv4(bare);
  if (v4) return v4[0] === 100 && (v4[1] & 0xc0) === 64;
  if (bare.startsWith("fd7a:115c:a1e0:")) return true;
  return bare.endsWith(".ts.net") && bare.length > ".ts.net".length;
}

/** The four numbers of an IPv4 address as `URL` writes one, which it does for every form it reads (`127.1`,
 * `0x7f.0.0.1`); null for a name. */
function ipv4(host: string): number[] | null {
  const parts = host.split(".");
  if (parts.length !== 4 || !parts.every((part) => /^\d{1,3}$/.test(part))) return null;
  const numbers = parts.map(Number);
  return numbers.every((number) => number <= 255) ? numbers : null;
}

// The map.

export type MapNode = {
  id: string;
  label: string;
  icon: string;
  /** `local` is this computer; `out` one it links to; `in` one linked to it; `both` either way. */
  kind: "local" | "out" | "in" | "both";
  tone: Tone;
  detail: string;
  x: number;
  y: number;
};

export type MapEdge = { id: string; from: string; to: string; access: Access; width: number; tone: Tone };

export type MapLayout = { nodes: MapNode[]; edges: MapEdge[] };

/** This computer in the middle and every computer it links to or that links to it on a ring around it: a line
 * from the computer that works to the one it works on, as thick as the access it has there. */
export function mapOf(view: Pick<LinkedHostsView, "name" | "links" | "inbound" | "now">): MapLayout {
  const others = new Map<string, MapNode>();
  const edges: MapEdge[] = [];
  for (const link of view.links) {
    const status = linkStatus(link);
    const key = link.environment || link.id;
    others.set(key, {
      id: link.id,
      label: link.label,
      icon: link.icon,
      kind: "out",
      tone: status.tone,
      detail: status.text,
      x: 0,
      y: 0,
    });
    edges.push({
      id: `out:${link.id}`,
      from: LOCAL_NODE,
      to: link.id,
      access: link.access,
      width: accessWidth(link.access),
      tone: status.tone,
    });
  }
  for (const inbound of view.inbound) {
    const key = inbound.environment || inbound.id;
    const known = others.get(key);
    const id = known?.id ?? `in:${inbound.id}`;
    if (known) known.kind = "both";
    else
      others.set(key, {
        id,
        label: inbound.label,
        icon: "",
        kind: "in",
        tone: "neutral",
        detail: inboundStatus(inbound, view.now),
        x: 0,
        y: 0,
      });
    edges.push({
      id: `in:${inbound.id}`,
      from: id,
      to: LOCAL_NODE,
      access: inbound.access,
      width: accessWidth(inbound.access),
      tone: "neutral",
    });
  }
  const ring = [...others.values()];
  const radius = Math.max(150, ring.length * 34);
  ring.forEach((node, at) => {
    const angle = -Math.PI / 2 + (2 * Math.PI * at) / ring.length;
    node.x = Math.round(Math.cos(angle) * radius);
    node.y = Math.round(Math.sin(angle) * radius);
  });
  const local: MapNode = {
    id: LOCAL_NODE,
    label: view.name || "This computer",
    icon: "desktop",
    kind: "local",
    tone: "success",
    detail: "This computer",
    x: 0,
    y: 0,
  };
  return { nodes: [local, ...ring], edges };
}

export const LOCAL_NODE = "local";

/** The nodes whose name holds `query`, any case; every node for an empty query. */
export function mapMatches(nodes: readonly MapNode[], query: string): Set<string> {
  const wanted = query.trim().toLowerCase();
  return new Set(nodes.filter((node) => !wanted || node.label.toLowerCase().includes(wanted)).map((node) => node.id));
}

export type Box = { x: number; y: number; width: number; height: number };

/** The box around `nodes`, with `margin` on each side. */
export function boundsOf(nodes: readonly MapNode[], margin = 60): Box {
  if (!nodes.length) return { x: -margin, y: -margin, width: 2 * margin, height: 2 * margin };
  const xs = nodes.map((node) => node.x);
  const ys = nodes.map((node) => node.y);
  const left = Math.min(...xs) - margin;
  const top = Math.min(...ys) - margin;
  return { x: left, y: top, width: Math.max(...xs) + margin - left, height: Math.max(...ys) + margin - top };
}

export type View = { x: number; y: number; scale: number };

export const MIN_SCALE = 0.25;
export const MAX_SCALE = 4;

/** The view that shows all of `box` in a `width` by `height` frame, centred. */
export function fit(box: Box, width: number, height: number): View {
  const scale = clamp(Math.min(width / box.width, height / box.height), MIN_SCALE, 1.5);
  return {
    scale,
    x: width / 2 - (box.x + box.width / 2) * scale,
    y: height / 2 - (box.y + box.height / 2) * scale,
  };
}

/** `view` zoomed by `factor` around the frame point (`atX`, `atY`), which stays where it is. */
export function zoom(view: View, factor: number, atX: number, atY: number): View {
  const scale = clamp(view.scale * factor, MIN_SCALE, MAX_SCALE);
  const applied = scale / view.scale;
  return { scale, x: atX - (atX - view.x) * applied, y: atY - (atY - view.y) * applied };
}

/** The nodes inside a rectangle drawn on the frame, in the map's own coordinates. */
export function inRectangle(
  nodes: readonly MapNode[],
  view: View,
  from: [number, number],
  to: [number, number],
): string[] {
  const [left, right] = [Math.min(from[0], to[0]), Math.max(from[0], to[0])];
  const [top, bottom] = [Math.min(from[1], to[1]), Math.max(from[1], to[1])];
  return nodes
    .filter((node) => {
      const x = node.x * view.scale + view.x;
      const y = node.y * view.scale + view.y;
      return x >= left && x <= right && y >= top && y <= bottom;
    })
    .map((node) => node.id);
}

/** The next node from `current` in the direction of an arrow key, by angle and distance; null when none lies that way. */
export function nextNode(
  nodes: readonly MapNode[],
  current: string | null,
  key: "ArrowUp" | "ArrowDown" | "ArrowLeft" | "ArrowRight",
): string | null {
  const from = nodes.find((node) => node.id === current) ?? nodes[0];
  if (!from) return null;
  if (!current) return from.id;
  const [dx, dy] = { ArrowUp: [0, -1], ArrowDown: [0, 1], ArrowLeft: [-1, 0], ArrowRight: [1, 0] }[key];
  let best: { id: string; score: number } | null = null;
  for (const node of nodes) {
    if (node.id === from.id) continue;
    const [vx, vy] = [node.x - from.x, node.y - from.y];
    const along = vx * dx + vy * dy;
    if (along <= 0) continue;
    const across = Math.abs(vx * dy - vy * dx);
    const score = along + 2 * across;
    if (!best || score < best.score) best = { id: node.id, score };
  }
  return best?.id ?? null;
}

function clamp(value: number, low: number, high: number): number {
  return Math.min(high, Math.max(low, value));
}

// A linked session's records, as the pane shows them.

export type Line = {
  seq: number;
  kind: "user" | "agent" | "tool" | "turn" | "error" | "title" | "waits";
  text: string;
};

const TEXT_MAX = 20_000;

/** The lines of a linked session's transcript, as `linked_hosts_records` returns it, and whether a turn runs there.
 * Only text is taken from what the other computer sent; anything else in a record is left out. */
export function readTranscript(transcript: unknown): { working: boolean; lines: Line[]; last: number } {
  const value = (transcript ?? {}) as { records?: unknown; working?: unknown };
  const records = Array.isArray(value.records) ? value.records : [];
  const lines = records.flatMap((record) => {
    const line = lineOf(record);
    return line ? [line] : [];
  });
  return {
    working: turnRuns(records) ?? value.working === true,
    lines,
    last: lines.reduce((most, line) => Math.max(most, line.seq), 0),
  };
}

/** The records of `session` in an `updates` event of a followed session, as lines, and whether a turn runs after
 * them: null when they neither start nor end one. What does not read is left out. */
export function readUpdates(data: string, session: string): { lines: Line[]; working: boolean | null } {
  let updates: unknown;
  try {
    updates = JSON.parse(data);
  } catch {
    return { lines: [], working: null };
  }
  const records = (Array.isArray(updates) ? updates : []).flatMap((update) => {
    const { session: of, record } = (update ?? {}) as { session?: unknown; record?: unknown };
    return of === session && record ? [record] : [];
  });
  return {
    lines: records.flatMap((record) => {
      const line = lineOf(record);
      return line ? [line] : [];
    }),
    working: turnRuns(records),
  };
}

/** Whether the last turn of `records` still runs: null when none starts or ends there. */
function turnRuns(records: readonly unknown[]): boolean | null {
  let runs: boolean | null = null;
  for (const record of records) {
    const type = ((record as { event?: { type?: unknown } } | null)?.event ?? {}).type;
    if (type === "turn_start") runs = true;
    else if (type === "turn_end") runs = false;
  }
  return runs;
}

/** Adds `more` to `lines`, each `seq` once, in order. */
export function mergeLines(lines: readonly Line[], more: readonly Line[]): Line[] {
  const bySeq = new Map(lines.map((line) => [line.seq, line]));
  for (const line of more) bySeq.set(line.seq, line);
  return [...bySeq.values()].sort((first, second) => first.seq - second.seq);
}

function lineOf(record: unknown): Line | null {
  if (!record || typeof record !== "object") return null;
  const { seq, event } = record as { seq?: unknown; event?: unknown };
  if (typeof seq !== "number" || !event || typeof event !== "object") return null;
  const fields = event as Record<string, unknown>;
  const text = (name: string) => (typeof fields[name] === "string" ? (fields[name] as string) : "");
  const cut = (said: string) => (said.length > TEXT_MAX ? `${said.slice(0, TEXT_MAX)}…` : said);
  switch (fields.type) {
    case "user":
      return { seq, kind: "user", text: cut(text("text")) };
    case "agent_text":
      return { seq, kind: "agent", text: cut(text("text")) };
    case "tool_call":
      return { seq, kind: "tool", text: cut(text("title") || text("name") || text("kind") || "Tool call") };
    case "turn_end":
      return { seq, kind: "turn", text: text("stop_reason") };
    case "error":
      return { seq, kind: "error", text: cut(text("message")) };
    case "title":
      return { seq, kind: "title", text: cut(text("title")) };
    case "permission":
    case "question":
      return { seq, kind: "waits", text: "Waits for an answer from that computer's owner." };
    default:
      return null;
  }
}

// A linked computer's sessions, as the link reads them.

export type RemoteSession = { id: string; title: string; folder: string; started: boolean };

/** The sessions `linked_hosts_sessions` returned: that computer's list, its private sessions left out there, and which
 * of them this computer started. Only text is taken. */
export function readSessions(value: unknown): RemoteSession[] {
  const { sessions, started } = (value ?? {}) as { sessions?: unknown; started?: unknown };
  const ours = new Set(Array.isArray(started) ? started.filter((id): id is string => typeof id === "string") : []);
  return (Array.isArray(sessions) ? sessions : []).flatMap((session) => {
    const fields = (session ?? {}) as Record<string, unknown>;
    if (typeof fields.id !== "string" || !fields.id) return [];
    const text = (name: string) => (typeof fields[name] === "string" ? (fields[name] as string) : "");
    return [
      { id: fields.id, title: text("title"), folder: text("folder") || text("cwd"), started: ours.has(fields.id) },
    ];
  });
}

/** A session's name in a list: its title, or what it is when it has none yet. */
export function sessionTitle(session: Pick<RemoteSession, "title">): string {
  return session.title.trim() || "Untitled session";
}

// What the settings say once a change is made.

/** What forgetting a link did, both sides, and whether that needs the owner's eye. */
export function forgottenNotice(forgotten: Forgotten): { tone: Tone; text: string } {
  const { label } = forgotten;
  switch (forgotten.there) {
    case "ended":
      return { tone: "success", text: `Forgot ${label}. It ended the link there too.` };
    case "already-ended":
      return { tone: "success", text: `Forgot ${label} here. The link had already ended there.` };
    case "not-told":
      return {
        tone: "warning",
        text: `Forgot ${label} here. Linked environments are off here, so ${label} was not told: the link there ends once it goes unused, or when revoked there.`,
      };
    case "no-answer":
      return {
        tone: "warning",
        text: `Forgot ${label} here. It did not answer, so the link ends there at its next call, or once it goes unused.`,
      };
  }
}

/** What linking did: linked, linked again, and the link back when it was asked for. */
export function linkedNotice(result: LinkResult, here: string, askedBack: boolean): { tone: Tone; text: string } {
  const { linked } = result;
  const made = linked.renewed
    ? `Linked ${linked.label} again, with ${accessTitle(linked.access)}.`
    : `Linked ${linked.label}, with ${accessTitle(linked.access)}.`;
  if (!askedBack) return { tone: "success", text: made };
  if (result.back)
    return { tone: "warning", text: `${made} Could not link ${linked.label} back to ${here}: ${result.back}` };
  return { tone: "success", text: `Linked ${here} and ${linked.label} both ways.` };
}

/** "Link several…" as the map's selection starts it: a line for each computer whose address is known, waiting for
 * its code, and a comment for the rest. Nothing is linked until the owner adds the codes. */
export function severalDraft(view: Pick<LinkedHostsView, "links" | "inbound">, ids: readonly string[]): string {
  const lines: string[] = [];
  for (const id of ids) {
    const link = view.links.find((each) => each.id === id);
    if (link) {
      const origin = link.routes[0]?.origin ?? "";
      if (!ended(link)) lines.push(`# ${link.label} is already linked.`);
      else if (origin) lines.push(`# ${link.label}: add a pairing code made on it after its address.`, `${origin} `);
      else lines.push(`# ${link.label}: its address, then a pairing code made on it.`);
      continue;
    }
    const inbound = view.inbound.find((each) => `in:${each.id}` === id);
    if (inbound) lines.push(`# ${inbound.label}: its address, then a pairing code made on it.`);
  }
  return lines.join("\n");
}

/** Updating a policy or changing the switch already emits a change event. Never poll a disabled host. */
export function linkedHostsInterval(view?: LinkedHostsView) {
  if (!view?.enabled || view.locked) return false;
  return view.invitations.length ? 5000 : MINUTE;
}
