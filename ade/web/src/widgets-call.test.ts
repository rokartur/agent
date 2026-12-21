// The widget a call saved (MOB-07, MOB-08): T3 shows a finished `t3_widget_set` whose answer names a widget as a Home
// Screen widget row, and nothing for a failed one.
import { describe, expect, test } from "vitest";
import type { Call } from "./thread";
import { widgetOfCall } from "./widgets-call";

const answer = { widget: { id: "home-widget:1", title: "Release", elements: [] }, placement: "Saved." };
const call = (title: string, status = "completed", text = JSON.stringify(answer)): Call => ({
  id: "c1",
  title,
  kind: "other",
  status,
  input: { title: "Release", elements: [{ type: "text", text: "x" }] },
  content: [{ type: "content", content: { type: "text", text } }],
  output: null,
});

describe("the widget an agent set", () => {
  test("comes from a finished WidgetSet or agent_widget_set call whose answer names the widget", () => {
    expect(widgetOfCall(call("WidgetSet {title: Release, elements: [{type: text, text: x}]}"))).toEqual({
      id: "home-widget:1",
      title: "Release",
    });
    expect(widgetOfCall(call("WidgetSet"))).toEqual({ id: "home-widget:1", title: "Release" });
    expect(widgetOfCall(call("mcp__agent__agent_widget_set {title: Release}"))?.id).toBe("home-widget:1");
    expect(widgetOfCall({ ...call("agent_widget_set"), content: [], output: answer })?.id).toBe("home-widget:1");
  });

  test("comes from nothing else", () => {
    expect(widgetOfCall(call("WidgetSet", "failed"))).toBeNull();
    expect(widgetOfCall(call("WidgetSet", "in_progress"))).toBeNull();
    expect(widgetOfCall(call("WidgetList", "completed", JSON.stringify({ widgets: [answer.widget] })))).toBeNull();
    expect(widgetOfCall(call("WidgetSetter"))).toBeNull();
    expect(widgetOfCall(call("t3_widget_set"))).toBeNull();
    expect(
      widgetOfCall(call("WidgetSet", "completed", "A private session (--no-session) has no Home Screen widgets.")),
    ).toBeNull();
    expect(widgetOfCall(call("WidgetSet", "completed", JSON.stringify({ widget: { id: " " } })))).toBeNull();
    expect(
      widgetOfCall(call("WidgetSet", "completed", JSON.stringify({ widget: { id: "x".repeat(201) } }))),
    ).toBeNull();
  });
});
