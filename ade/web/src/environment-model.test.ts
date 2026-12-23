import { describe, expect, test } from "vitest";
import type { EnvironmentsView, HostView, JobEvent, LocalView } from "./environment-ipc";
import {
  ago,
  foldJob,
  hostStatus,
  localStatus,
  mergeJobEvents,
  nameProblem,
  startable,
  targetProblem,
  weightSummary,
} from "./environment-model";

const host = (over: Partial<HostView>): HostView => ({
  id: "studio",
  name: "studio",
  label: "studio",
  icon: "",
  kind: "tailnet",
  online: true,
  saved: true,
  discovered: false,
  is_default: false,
  listener: { kind: "unknown" },
  route: null,
  weight: 50,
  often_offline: false,
  facts: null,
  ...over,
});

const local = (over: Partial<LocalView>): LocalView => ({
  name: "laptop",
  login: "me@example.com",
  tailscale: { kind: "running" },
  addresses: ["100.64.0.1"],
  tagged: false,
  serve_tailnet: true,
  port: 24368,
  service: { kind: "not_installed" },
  service_log: "",
  listening: false,
  weight: 50,
  ...over,
});

const view = (hosts: HostView[], over: Partial<EnvironmentsView> = {}): EnvironmentsView => ({
  platform: "macos",
  checked: 1,
  agent: "agent 0.1.149",
  local: local({}),
  default_environment: "local",
  balancing: false,
  remote_only: false,
  hosts,
  devices: [],
  notices: [],
  ...over,
});

const line = (seq: number, text: string): JobEvent => ({ job: "j", seq, update: { kind: "line", text, error: false } });

describe("host status", () => {
  test("says nothing about reachability before a refresh asked", () => {
    expect(hostStatus(host({}), false).label).toBe("Not asked yet");
  });
  test("counts the sessions of a listener that answered", () => {
    const status = hostStatus(host({ listener: { kind: "up", sessions: 3, busy: 1 } }), true);
    expect(status).toMatchObject({ label: "Ready", tone: "success", detail: "3 running, 1 working" });
  });
  test("tells an online host whose listener is silent from an offline one", () => {
    expect(hostStatus(host({ listener: { kind: "down", reason: "refused" } }), true).label).toBe("Not accepting");
    expect(hostStatus(host({ online: false }), true).label).toBe("Offline");
  });
  test("a host known by its route only needs a check, then agent, then Tailscale", () => {
    const routed = host({ id: "ssh:box", name: null, kind: "ssh", route: { kind: "ssh", target: "box" } });
    expect(hostStatus(routed, true).label).toBe("Not checked");
    const facts = {
      os: "Linux",
      arch: "x86_64",
      agent: "",
      latest: null,
      update_problem: null,
      service: "",
      tailscale: "",
      name: "",
      unsupported: false,
      checked: 1,
    };
    expect(hostStatus({ ...routed, facts }, true).label).toBe("No agent");
    expect(hostStatus({ ...routed, facts: { ...facts, agent: "agent 0.1.149" } }, true).label).toBe("No Tailscale");
  });
});

describe("local status", () => {
  test("names the missing piece, most basic first", () => {
    expect(localStatus(local({ tailscale: null }), "macos").label).toBe("Not asked yet");
    expect(localStatus(local({ tailscale: { kind: "missing" } }), "macos").label).toBe("Tailscale not installed");
    expect(localStatus(local({ tailscale: { kind: "stopped", state: "Stopped" } }), "macos").tone).toBe("warning");
    expect(localStatus(local({ tagged: true }), "macos").label).toBe("Tagged device");
    expect(localStatus(local({}), "macos").label).toBe("Not accepting");
  });
  test("accepts only when the port answers", () => {
    const running = local({ service: { kind: "running", pid: 7 } });
    expect(localStatus(running, "macos").label).toBe("Starting");
    expect(localStatus({ ...running, listening: true }, "macos")).toMatchObject({
      label: "Accepting sessions",
      tone: "success",
    });
  });
  test("warns about a listener started by hand", () => {
    expect(localStatus(local({ listening: true }), "macos")).toMatchObject({
      label: "Accepting sessions",
      tone: "warning",
    });
  });
});

describe("jobs", () => {
  test("a replay and the live events merge once and in order", () => {
    const merged = mergeJobEvents([line(3, "c"), line(2, "b")], [line(1, "a"), line(2, "b")]);
    expect(merged.map((event) => event.seq)).toEqual([1, 2, 3]);
  });
  test("a question stays open until it closes or the job ends", () => {
    const prompt: JobEvent = {
      job: "j",
      seq: 2,
      update: { kind: "prompt", prompt: "p1", text: "Password:", secret: true, confirm: false },
    };
    const open = foldJob([line(1, "a"), prompt]);
    expect(open.prompts).toEqual([{ prompt: "p1", text: "Password:", secret: true, confirm: false }]);
    expect(foldJob([prompt, { job: "j", seq: 3, update: { kind: "prompt_closed", prompt: "p1" } }]).prompts).toEqual(
      [],
    );
    const ended = foldJob([prompt, { job: "j", seq: 3, update: { kind: "end", ok: false, message: "Canceled." } }]);
    expect(ended).toMatchObject({ prompts: [], end: { ok: false, message: "Canceled." } });
  });
});

describe("forms", () => {
  test("a name is one DNS label and not a reserved word", () => {
    expect(nameProblem("studio")).toBe("");
    expect(nameProblem(" mac-mini ")).toBe("");
    expect(nameProblem("-o ProxyCommand=x")).not.toBe("");
    expect(nameProblem("studio.tail.ts.net")).not.toBe("");
    expect(nameProblem("Local")).toBe("Local is reserved.");
  });
  test("an ssh target cannot start an option or carry a space", () => {
    expect(targetProblem("me@box")).toBe("");
    expect(targetProblem("[fe80::1%en0]")).toBe("");
    expect(targetProblem("-oProxyCommand=x")).not.toBe("");
    expect(targetProblem("box; rm -rf /")).not.toBe("");
    expect(targetProblem("@box")).not.toBe("");
  });
});

test("weights other than Normal are summed up, routes without a name left out", () => {
  const hosts = [
    host({ weight: 100 }),
    host({ id: "mini", name: "mini", label: "mini", weight: 0 }),
    host({ id: "ssh:box", name: null, label: "box", weight: 25 }),
  ];
  expect(weightSummary(view(hosts))).toBe("studio prefer · mini manual only");
  expect(weightSummary(view([host({})]))).toBe("");
});

test("ready hosts come first, offline last, routes without a name never", () => {
  const hosts = [
    host({ id: "zed", name: "zed", label: "zed", online: false }),
    host({ id: "mini", name: "mini", label: "mini" }),
    host({ id: "ssh:box", name: null, label: "box" }),
    host({ listener: { kind: "up", sessions: 0, busy: 0 } }),
  ];
  expect(startable(view(hosts)).map((each) => each.id)).toEqual(["studio", "mini", "zed"]);
});

test("ago rounds to the unit a glance needs", () => {
  expect(ago(0, 10_000)).toBe("just now");
  expect(ago(0, 180_000)).toBe("3 min ago");
  expect(ago(0, 2 * 3_600_000)).toBe("2 h ago");
  expect(ago(0, 3 * 86_400_000)).toBe("3 d ago");
});
