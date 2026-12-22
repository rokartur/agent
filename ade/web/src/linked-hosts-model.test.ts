// What the linked environments view means for the owner: each state of a link in words, the addresses the forms take,
// pull request sharing on both sides, the load balancing weights, the map's layout and moves, and what a linked
// computer's session records become. Pure functions, so each case is a line.
import { describe, expect, test } from "vitest";
import { DAY, MINUTE, NOW, inbound, invitation, link, linked, request } from "./linked-hosts-fixtures";
import {
  ACCESSES,
  LOCAL_NODE,
  accessOptions,
  accessTitle,
  accessWidth,
  addressProblem,
  boundsOf,
  ended,
  fit,
  foldWeight,
  forgottenNotice,
  inRectangle,
  inboundStatus,
  invitationLeft,
  linkStatus,
  linkedHostsInterval,
  linkedNotice,
  looksLikeCode,
  mapMatches,
  mapOf,
  mergeLines,
  nextNode,
  outcomeText,
  outcomeTone,
  prInEffect,
  prSharing,
  prSummary,
  readSessions,
  readTranscript,
  readUpdates,
  requestOutcome,
  requestTitle,
  severalDraft,
  since,
  tighterAccess,
  until,
  weightSummary,
  weightTitle,
  zoom,
} from "./linked-hosts-model";

describe("access", () => {
  test("the pickers offer every access before the app answers, and the app's own once it does", () => {
    expect(accessOptions(undefined).map((option) => option.access)).toEqual(ACCESSES);
    expect(accessOptions([]).map((option) => option.title)).toEqual([
      "Read only",
      "Supervised",
      "Auto-accept edits",
      "Auto",
      "Full access",
    ]);
    const own = [{ access: "ask" as const, title: "Ask", description: "Asks." }];
    expect(accessOptions(own)).toBe(own);
  });

  test("the tighter of two accesses wins, and a line thickens with what a link may do", () => {
    expect(tighterAccess("full-access", "ask")).toBe("ask");
    expect(tighterAccess("read-only", "auto")).toBe("read-only");
    const widths = ACCESSES.map(accessWidth);
    expect(widths).toEqual([...widths].sort((first, second) => first - second));
    expect(new Set(widths).size).toBe(ACCESSES.length);
    expect(accessTitle("accept-edits")).toBe("Auto-accept edits");
  });
});

describe("a link's state", () => {
  test("each status says what it means and what to do", () => {
    expect(linkStatus(link())).toEqual({ tone: "success", text: "Reachable" });
    expect(linkStatus(link({ expires_in_days: 1 }))).toEqual({
      tone: "warning",
      text: "Expires in 1 day. Link it again to renew.",
    });
    expect(linkStatus(link({ status: "expired" })).text).toBe("Expired. Link it again with a new pairing code.");
    expect(linkStatus(link({ status: "revoked", detail: "" })).text).toContain("Revoked on that computer");
    expect(linkStatus(link({ status: "failing", detail: "It refused the call." }))).toEqual({
      tone: "danger",
      text: "It refused the call.",
    });
    expect(linkStatus(link({ status: "unreachable", detail: "" }))).toEqual({
      tone: "neutral",
      text: "Not answering right now.",
    });
    expect(linkStatus(link({ status: "unchecked" })).text).toBe("Not checked yet.");
  });

  test("only an expired or revoked link has ended", () => {
    const statuses = ["reachable", "unreachable", "failing", "unchecked", "expired", "revoked"] as const;
    expect(statuses.filter((status) => ended({ status }))).toEqual(["expired", "revoked"]);
  });

  test("times read as words, both ways", () => {
    expect(since(NOW - 30_000, NOW)).toBe("just now");
    expect(since(0, NOW)).toBe("just now");
    expect(since(NOW - 5 * MINUTE, NOW)).toBe("5 minutes ago");
    expect(since(NOW - 2 * DAY, NOW)).toBe("2 days ago");
    expect(until(NOW + 30_000, NOW)).toBe("in 1 minute");
    expect(until(NOW + 3 * DAY, NOW)).toBe("in 3 days");
    expect(until(NOW - 1, NOW)).toBe("now");
  });

  test("a computer linked to this one says its access, its use and its end", () => {
    expect(inboundStatus(inbound({ started: 2 }), NOW)).toBe(
      "Supervised · Linked 1 day ago · 2 sessions started here · ends in 29 days unless used",
    );
    expect(inboundStatus(inbound({ used: NOW - 5 * MINUTE }), NOW)).toContain("Last used 5 minutes ago");
    expect(invitationLeft(invitation(), NOW)).toBe("Expires in 4 minutes");
    expect(invitationLeft(invitation({ expires: NOW }), NOW)).toBe("Expired");
  });
});

describe("addresses", () => {
  test("https goes anywhere; plain http only to this computer or inside a tailnet", () => {
    for (const address of [
      "https://build-box.example.com",
      "https://studio.example.ts.net:8443",
      "http://localhost:4000",
      "http://127.0.0.1:4000",
      "http://127.1:4000",
      "http://[::1]:4000",
      "http://100.64.0.1:4000",
      "http://100.127.255.254",
      "http://[fd7a:115c:a1e0::1]:4000",
      "http://studio.tail1234.ts.net",
    ])
      expect(addressProblem(address), address).toBe("");
  });

  test("a name that only starts or ends like a safe one is a name, and plain http to it is refused", () => {
    for (const address of [
      "http://127.evil.tld",
      "http://127.0.0.1.example.com",
      "http://localhost.example.com",
      "http://100.64.0.1.example.com",
      "http://100.128.0.1",
      "http://100.63.255.255",
      "http://ts.net",
      "http://studio.ts.net.example.com",
      "http://192.168.1.20:4000",
    ])
      expect(addressProblem(address), address).toContain("Plain http");
  });

  test("an address is an origin alone, without a password, a path or another scheme", () => {
    expect(addressProblem("")).toBe("");
    expect(addressProblem("studio")).toContain("not an address");
    expect(addressProblem("ftp://studio.example.ts.net")).toContain("https:// or http://");
    expect(addressProblem("https://me:secret@studio.example.ts.net")).toContain("no user name or password");
    expect(addressProblem("https://studio.example.ts.net/client/v1")).toContain("without a path");
    expect(addressProblem("https://studio.example.ts.net/?token=x")).toContain("without a path");
  });

  test("a pairing code is twelve letters and digits, with or without dashes", () => {
    expect(looksLikeCode("WXYZ-2345-6789")).toBe(true);
    expect(looksLikeCode("wxyz 2345 6789")).toBe(true);
    expect(looksLikeCode("WXYZ-2345-678")).toBe(false);
    expect(looksLikeCode("WXYZ-2345-678O"), "no O, which reads as zero").toBe(false);
  });
});

describe("load balancing and pull requests", () => {
  test("a stored weight folds to one of the four, by T3 Code's names", () => {
    expect([100, 80, 50, 49, 1, 0, -5, undefined].map(foldWeight)).toEqual([100, 100, 50, 25, 25, 0, 0, 50]);
    expect([100, 50, 25, 0].map(weightTitle)).toEqual(["Prefer", "Normal", "Less often", "Manual only"]);
  });

  test("the summary names only the computers that do not weigh as the rest, and ended links not at all", () => {
    expect(weightSummary(linked())).toBe("Off");
    expect(weightSummary(linked({ balancing: true }))).toBe("Every computer weighs the same.");
    const view = linked({
      balancing: true,
      local_weight: 0,
      links: [link({ weight: 100 }), link({ id: "l2", label: "Old", weight: 25, status: "expired" })],
    });
    expect(weightSummary(view)).toBe("This computer: Manual only · Studio: Prefer");
  });

  test("pull requests go through only as far as both computers allow", () => {
    expect(prInEffect("act", "read")).toBe("read");
    expect(prInEffect("read", "off")).toBe("off");
    expect(prSharing(link())).toEqual({ tone: "neutral", text: "Off" });
    expect(prSharing(link({ pr: "read" })).text).toBe(
      "On here. Studio does not share pull requests yet: turn it on there too.",
    );
    expect(prSharing(link({ pr: "act", remote_pr: "read" })).text).toBe(
      "Reading only: Studio allows reading, not acting.",
    );
    expect(prSharing(link({ pr: "act", remote_pr: "act" }))).toEqual({
      tone: "success",
      text: "Read and act through Studio.",
    });
    expect(prSummary(linked())).toBe("Off");
    expect(
      prSummary(
        linked({ links: [link({ pr: "read" })], inbound: [inbound({ pr: "act" }), inbound({ id: "i2", pr: "act" })] }),
      ),
    ).toBe("Read PRs: Studio · Read and act: Laptop");
  });
});

describe("what the settings say", () => {
  test("each line of Link several… in words and colour", () => {
    expect(outcomeText("code-refused")).toBe("Code refused");
    expect(outcomeTone("kept")).toBe("success");
    expect(outcomeTone("unreachable")).toBe("neutral");
    expect(outcomeTone("wrong-environment")).toBe("danger");
  });

  test("a request says that the agent here asks to work there, never the other way", () => {
    expect(requestTitle(request())).toBe("An agent asks to work on Build box");
    expect(requestTitle(request({ name: "", address: "https://gpu.example.ts.net" }))).toBe(
      "An agent asks to work on https://gpu.example.ts.net",
    );
    expect(requestTitle(request({ name: " ", address: "" }))).toBe("An agent asks to work on another computer");
    expect(requestOutcome(request())).toBe("");
    expect(requestOutcome(request({ state: "declined" }))).toBe("Declined. The agent was told.");
    expect(requestOutcome(request({ state: "linked", outcome: "The user linked Build box." }))).toBe(
      "The user linked Build box.",
    );
  });

  test("forgetting says whether the other computer ended the link too", () => {
    expect(forgottenNotice({ label: "Studio", there: "ended" })).toEqual({
      tone: "success",
      text: "Forgot Studio. It ended the link there too.",
    });
    expect(forgottenNotice({ label: "Studio", there: "already-ended" })).toEqual({
      tone: "success",
      text: "Forgot Studio here. The link had already ended there.",
    });
    const off = forgottenNotice({ label: "Studio", there: "not-told" });
    expect(off.tone).toBe("warning");
    expect(off.text).toContain("Linked environments are off here, so Studio was not told");
    const silent = forgottenNotice({ label: "Studio", there: "no-answer" });
    expect(silent.tone).toBe("warning");
    expect(silent.text).toContain("It did not answer");
  });

  test("linking says how it went both ways", () => {
    const result = { linked: { id: "l1", label: "Studio", access: "auto" as const, renewed: false }, back: "" };
    expect(linkedNotice(result, "Desk", false)).toEqual({ tone: "success", text: "Linked Studio, with Auto." });
    expect(linkedNotice({ ...result, linked: { ...result.linked, renewed: true } }, "Desk", false).text).toBe(
      "Linked Studio again, with Auto.",
    );
    expect(linkedNotice(result, "Desk", true).text).toBe("Linked Desk and Studio both ways.");
    expect(linkedNotice({ ...result, back: "Turn on client access first." }, "Desk", true)).toEqual({
      tone: "warning",
      text: "Linked Studio, with Auto. Could not link Studio back to Desk: Turn on client access first.",
    });
  });

  test("Link several… from the map writes what it knows and leaves each code to the owner", () => {
    const view = linked({
      links: [
        link(),
        link({
          id: "l2",
          label: "Old box",
          status: "expired",
          routes: [{ origin: "https://old.example.ts.net", in_use: false, refused: false }],
        }),
        link({ id: "l3", label: "Gone", status: "revoked", routes: [] }),
      ],
    });
    expect(severalDraft(view, ["l1", "l2", "l3", "in:i1", "nothing"]).split("\n")).toEqual([
      "# Studio is already linked.",
      "# Old box: add a pairing code made on it after its address.",
      "https://old.example.ts.net ",
      "# Gone: its address, then a pairing code made on it.",
      "# Laptop: its address, then a pairing code made on it.",
    ]);
  });
});

describe("the map", () => {
  test("this computer in the middle, each other one once, a line from the one that works to the one it works on", () => {
    const view = linked({
      links: [link(), link({ id: "l2", environment: "env-laptop", label: "Laptop here", access: "full-access" })],
      inbound: [inbound(), inbound({ id: "i2", environment: "env-tablet", label: "Tablet", access: "read-only" })],
    });
    const { nodes, edges } = mapOf(view);
    expect(nodes.map((node) => [node.id, node.kind])).toEqual([
      [LOCAL_NODE, "local"],
      ["l1", "out"],
      ["l2", "both"],
      ["in:i2", "in"],
    ]);
    expect(edges.map((edge) => [edge.from, edge.to])).toEqual([
      [LOCAL_NODE, "l1"],
      [LOCAL_NODE, "l2"],
      ["l2", LOCAL_NODE],
      ["in:i2", LOCAL_NODE],
    ]);
    expect(edges[1].width).toBeGreaterThan(edges[0].width);
    expect(edges[3].width).toBeLessThan(edges[2].width);
    const distances = nodes.slice(1).map((node) => Math.round(Math.hypot(node.x, node.y)));
    expect(new Set(distances).size, "the others on one ring").toBe(1);
  });

  test("search, fit and zoom", () => {
    const { nodes } = mapOf(linked());
    expect([...mapMatches(nodes, "stu")]).toEqual(["l1"]);
    expect(mapMatches(nodes, " ").size).toBe(nodes.length);
    const box = boundsOf(nodes);
    const view = fit(box, 640, 360);
    for (const node of nodes) {
      const [x, y] = [node.x * view.scale + view.x, node.y * view.scale + view.y];
      expect(x >= 0 && x <= 640 && y >= 0 && y <= 360, node.id).toBe(true);
    }
    const zoomed = zoom(view, 2, 100, 50);
    expect(zoomed.scale).toBeCloseTo(view.scale * 2);
    // The point under the pointer stays under it.
    const [mapX, mapY] = [(100 - view.x) / view.scale, (50 - view.y) / view.scale];
    expect(mapX * zoomed.scale + zoomed.x).toBeCloseTo(100);
    expect(mapY * zoomed.scale + zoomed.y).toBeCloseTo(50);
    expect(zoom(view, 1000, 0, 0).scale).toBe(4);
    expect(zoom(view, 0.0001, 0, 0).scale).toBe(0.25);
  });

  test("a rectangle selects what it covers, and the arrow keys move to the nearest computer that way", () => {
    const nodes = [
      {
        id: LOCAL_NODE,
        label: "Desk",
        icon: "",
        kind: "local" as const,
        tone: "success" as const,
        detail: "",
        x: 0,
        y: 0,
      },
      { id: "up", label: "Up", icon: "", kind: "out" as const, tone: "success" as const, detail: "", x: 0, y: -100 },
      {
        id: "right",
        label: "Right",
        icon: "",
        kind: "out" as const,
        tone: "success" as const,
        detail: "",
        x: 100,
        y: 10,
      },
    ];
    const view = { x: 200, y: 200, scale: 1 };
    expect(inRectangle(nodes, view, [250, 150], [350, 250])).toEqual(["right"]);
    expect(inRectangle(nodes, view, [350, 250], [150, 50]).sort()).toEqual([LOCAL_NODE, "right", "up"].sort());
    expect(nextNode(nodes, LOCAL_NODE, "ArrowUp")).toBe("up");
    expect(nextNode(nodes, LOCAL_NODE, "ArrowRight")).toBe("right");
    expect(nextNode(nodes, LOCAL_NODE, "ArrowLeft")).toBeNull();
    expect(nextNode(nodes, null, "ArrowDown"), "the first key lands on this computer").toBe(LOCAL_NODE);
  });
});

describe("a linked computer's sessions", () => {
  const record = (seq: number, event: Record<string, unknown>) => ({ seq, at: NOW, event });

  test("a transcript keeps only the text of what it knows, and knows whether a turn runs", () => {
    const transcript = {
      records: [
        record(1, { type: "user", text: "Run the tests" }),
        record(2, { type: "turn_start" }),
        record(3, { type: "agent_text", text: "<img src=x onerror=alert(1)>" }),
        record(4, { type: "tool_call", title: "cargo test", input: { secret: "kept there" } }),
        record(5, { type: "permission", tool: "Bash" }),
        record(6, { type: "something_new", text: "?" }),
        { seq: "7", event: { type: "user", text: "no seq" } },
        null,
      ],
    };
    const read = readTranscript(transcript);
    expect(read.lines).toEqual([
      { seq: 1, kind: "user", text: "Run the tests" },
      { seq: 3, kind: "agent", text: "<img src=x onerror=alert(1)>" },
      { seq: 4, kind: "tool", text: "cargo test" },
      { seq: 5, kind: "waits", text: "Waits for an answer from that computer's owner." },
    ]);
    expect(read.working).toBe(true);
    expect(read.last).toBe(5);
    expect(JSON.stringify(read)).not.toContain("kept there");
    expect(readTranscript({ records: [record(1, { type: "turn_end", stop_reason: "end_turn" })] }).working).toBe(false);
    expect(readTranscript(null)).toEqual({ working: false, lines: [], last: 0 });
    expect(
      readTranscript({ records: [record(1, { type: "agent_text", text: "x".repeat(30_000) })] }).lines[0].text,
    ).toHaveLength(20_001);
  });

  test("updates take the followed session's records only, and merge each once in order", () => {
    const data = JSON.stringify([
      { session: "s1", record: record(9, { type: "agent_text", text: "done" }) },
      { session: "s2", record: record(10, { type: "agent_text", text: "another session" }) },
      { session: "s1", record: record(11, { type: "turn_end", stop_reason: "end_turn" }) },
    ]);
    const updates = readUpdates(data, "s1");
    expect(updates.lines.map((line) => line.seq)).toEqual([9, 11]);
    expect(updates.working).toBe(false);
    expect(readUpdates("not json", "s1")).toEqual({ lines: [], working: null });
    expect(
      readUpdates(JSON.stringify([{ session: "s1", record: record(12, { type: "user", text: "hi" }) }]), "s1").working,
    ).toBeNull();
    const merged = mergeLines(
      [
        { seq: 3, kind: "user", text: "a" },
        { seq: 9, kind: "agent", text: "old" },
      ],
      updates.lines,
    );
    expect(merged.map((line) => [line.seq, line.text])).toEqual([
      [3, "a"],
      [9, "done"],
      [11, "end_turn"],
    ]);
  });

  test("the session list takes text only and marks the sessions this computer started", () => {
    const sessions = readSessions({
      sessions: [
        { id: "a", title: "Fix CI", cwd: "/Users/me/app", branch: "main" },
        { id: "b", title: 42, folder: "/srv/build" },
        { id: "", title: "no id" },
        "nonsense",
      ],
      started: ["b", 7],
    });
    expect(sessions).toEqual([
      { id: "a", title: "Fix CI", folder: "/Users/me/app", started: false },
      { id: "b", title: "", folder: "/srv/build", started: true },
    ]);
    expect(readSessions(undefined)).toEqual([]);
  });
});

test("HOST-09: the managed policy stops polling, including when a previous invitation is still waiting", () => {
  const waiting = linked({ enabled: true, invitations: [invitation()] });
  expect(linkedHostsInterval()).toBe(false);
  expect(linkedHostsInterval({ ...waiting, locked: "Managed by policy" })).toBe(false);
  expect(linkedHostsInterval({ ...waiting, enabled: false })).toBe(false);
  expect(linkedHostsInterval(waiting)).toBe(5000);
  expect(linkedHostsInterval({ ...waiting, invitations: [] })).toBe(MINUTE);
});
