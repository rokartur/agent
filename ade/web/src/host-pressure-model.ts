// Device-local reminders, one per computer and condition. Episode IDs come from that computer,
// deadlines from this device. No machine name or session identifier is written to storage.
import type { HostPressure, PressureKind, PressureNotice } from "./diagnostics-bindings";
export const PRESSURE_KEY = "ade.host-pressure.hide.v1";
export const kinds: readonly PressureKind[] = ["memory", "disk", "cpu", "io"];
export type Choice = "clear" | "hour" | "tomorrow";
export type Warning = { host: string; label: string; notices: PressureNotice[]; agents: HostPressure["agents"] };
type Hide = { host: string; kind: PressureKind; until: number | null; since: number | null };
export function readHides(text: string | null): Hide[] {
  try {
    const raw: unknown = JSON.parse(text ?? "[]");
    if (!Array.isArray(raw)) return [];
    return raw
      .filter(
        (v): v is Hide =>
          v &&
          typeof v.host === "string" &&
          kinds.includes(v.kind) &&
          (v.until === null ? Number.isSafeInteger(v.since) : Number.isSafeInteger(v.until)),
      )
      .slice(-256);
  } catch {
    return [];
  }
}
export function visibleWarnings(reports: Warning[], hidden: Hide[], now: number): Warning[] {
  return reports.flatMap((report) => {
    const notices = report.notices.filter(
      (n) =>
        !hidden.some(
          (h) =>
            h.host === report.host && h.kind === n.kind && (h.until === null ? h.since === n.since : now < h.until),
        ),
    );
    return notices.length ? [{ ...report, notices }] : [];
  });
}
export function canHideUntilClear(reports: Warning[]) {
  return reports.every((r) => r.notices.every((n) => n.since != null));
}
export function dismiss(hidden: Hide[], shown: Warning[], choice: Choice, now: number): Hide[] {
  const tomorrow = new Date(now);
  tomorrow.setHours(9, 0, 0, 0);
  tomorrow.setDate(tomorrow.getDate() + 1);
  const added = shown.flatMap((r) =>
    r.notices.map((n) => ({
      host: r.host,
      kind: n.kind,
      since: n.since ?? null,
      until: choice === "tomorrow" ? tomorrow.getTime() : choice === "hour" || n.since == null ? now + 3600000 : null,
    })),
  );
  return [
    ...hidden.filter(
      (h) => (h.until === null || h.until > now) && !added.some((a) => a.host === h.host && a.kind === h.kind),
    ),
    ...added,
  ].slice(-256);
}
