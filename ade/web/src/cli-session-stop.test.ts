import { describe, expect, it, vi } from "vitest";
import { waitForStoppedSession } from "./cli-session-stop";

describe("checking a stop acknowledgement", () => {
  const target = { session: "id", pid: 42, running: true };

  it("only refreshes while the exact session and server still appear together", async () => {
    const changed = [
      { ...target, pid: 55 },
      { ...target, session: "new" },
      { ...target, running: false },
    ];
    const refresh = vi.fn().mockResolvedValueOnce([target]).mockResolvedValue(changed);
    await waitForStoppedSession(target, refresh);
    expect(refresh).toHaveBeenCalledTimes(2);
  });

  it("leaves an actionable error if the process stays visible", async () => {
    const refresh = vi.fn(async () => [target]);
    await expect(waitForStoppedSession(target, refresh)).rejects.toThrow("Refresh");
    expect(refresh).toHaveBeenCalledTimes(3);
  });

  it("does not keep contacting a host that rejected a refresh", async () => {
    const refresh = vi.fn().mockRejectedValue(new Error("offline"));
    await expect(waitForStoppedSession(target, refresh)).rejects.toThrow("offline");
    expect(refresh).toHaveBeenCalledTimes(1);
  });
});
