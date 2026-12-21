// The sidebar's dialogs, rendered to a string: Custom snooze, a thread group's name and icon, the move to another
// project and the confirmations T3 Code asks before unpinning, archiving and deleting.
import type { ReactNode } from "react";
import { renderToStaticMarkup } from "react-dom/server";
import { describe, expect, it } from "vitest";
import {
  confirmation,
  CustomSnoozeBody,
  customSnoozeChoice,
  GroupBody,
  groupNameError,
  MoveBody,
  type SnoozeForm,
} from "./sidebar-dialogs";

const NOW = new Date(2026, 11, 16, 10, 0);
const noop = () => {};
const html = (node: ReactNode) => renderToStaticMarkup(node);
const text = (markup: string) =>
  markup
    .replace(/<[^>]+>/g, " ")
    .replace(/&quot;/g, '"')
    .replace(/&#x27;/g, "'")
    .replace(/&amp;/g, "&")
    .replace(/\s+/g, " ")
    .trim();
const labels = (markup: string) => [...markup.matchAll(/aria-label="([^"]*)"/g)].map((found) => found[1]);

describe("Custom snooze (BAR-38)", () => {
  const form = (patch: Partial<SnoozeForm> = {}): SnoozeForm => ({
    mode: "date",
    date: "2026-12-17",
    time: "09:00",
    amount: 2,
    unit: "hours",
    ...patch,
  });

  it("asks for a date and a time, or for a duration", () => {
    const date = html(<CustomSnoozeBody form={form()} error={null} onChange={noop} />);
    expect(labels(date)).toContain("Schedule type");
    expect(text(date)).toContain("Date and time");
    expect(text(date)).toContain("Duration");
    expect(date).toContain('type="date"');
    expect(date).toContain('type="time"');
    const duration = html(<CustomSnoozeBody form={form({ mode: "duration" })} error={null} onChange={noop} />);
    expect(text(duration)).toContain("Snooze for");
    expect(text(duration)).toContain("Hours");
    expect(duration).not.toContain('type="date"');
  });

  it("shows the error it was given", () => {
    const markup = html(
      <CustomSnoozeBody form={form()} error="Choose a valid date and time in the future." onChange={noop} />,
    );
    expect(markup).toContain('role="alert"');
    expect(text(markup)).toContain("Choose a valid date and time in the future.");
  });

  it("turns the form into a wake time, or the error T3 Code shows", () => {
    expect(customSnoozeChoice(form(), NOW)).toEqual({ until: new Date(2026, 11, 17, 9, 0).toISOString() });
    expect(customSnoozeChoice(form({ date: "2026-12-15" }), NOW)).toEqual({
      error: "Choose a valid date and time in the future.",
    });
    expect(customSnoozeChoice(form({ mode: "duration", amount: 0 }), NOW)).toEqual({
      error: "Enter a positive duration.",
    });
    expect(customSnoozeChoice(form({ mode: "duration", amount: 90, unit: "minutes" }), NOW)).toEqual({
      until: new Date(NOW.getTime() + 90 * 60_000).toISOString(),
    });
  });
});

describe("a thread group (BAR-58, BAR-59)", () => {
  it("names the field and rejects an empty name", () => {
    const markup = html(
      <GroupBody name="" icon="" color={null} groups={[]} error={groupNameError("  ")} onChange={noop} onPick={noop} />,
    );
    expect(labels(markup)).toContain("Group name");
    expect(labels(markup)).toContain("Group icon");
    expect(text(markup)).toContain("Name the group.");
    expect(groupNameError("Launch")).toBeNull();
  });

  it("lists the groups a thread can join", () => {
    const markup = html(
      <GroupBody
        name=""
        icon=""
        color={null}
        groups={[{ id: "g", name: "Launch", icon: "🚀", color: null, collapsed: false }]}
        error={null}
        onChange={noop}
        onPick={noop}
      />,
    );
    expect(text(markup)).toContain("Launch");
  });
});

describe("Move to project (BAR-53)", () => {
  it("lists the other projects and leaves out the one the thread is in", () => {
    const markup = html(
      <MoveBody
        from="/work/repo"
        projects={[
          { name: "repo", path: "/work/repo" },
          { name: "site", path: "/work/site" },
        ]}
        picked={null}
        onPick={noop}
      />,
    );
    expect(text(markup)).toContain("site");
    expect(text(markup)).not.toMatch(/\brepo\b/);
  });
});

describe("confirmations (BAR-25, BAR-40, BAR-42)", () => {
  it("asks as T3 Code does, one thread or several", () => {
    expect(confirmation("unpin", ["Fix login"])).toEqual({
      title: 'Unpin thread "Fix login"?',
      description: "This will move the thread out of your pinned section.",
      action: "Unpin",
      destructive: false,
    });
    expect(confirmation("unpin", ["a", "b"]).title).toBe("Unpin 2 threads?");
    expect(confirmation("archive", ["Fix login"]).title).toBe('Archive thread "Fix login"?');
    expect(confirmation("delete", ["Fix login"])).toEqual({
      title: 'Delete thread "Fix login"?',
      description: "This permanently clears conversation history for this thread.",
      action: "Delete",
      destructive: true,
    });
    expect(confirmation("delete", ["a", "b", "c"])).toMatchObject({
      title: "Delete 3 threads?",
      description: "This permanently clears conversation history for these threads.",
    });
    expect(confirmation("unpin-group", ["Launch"]).title).toBe('Unpin group "Launch"?');
  });
});
