import { useCallback, useEffect, useRef, useState } from "react";
import type { DevicePreferences } from "./settings-store";
import type { SessionRecord } from "./ipc";
import { onRecords } from "./live";

export type ReaderStatus = "Working" | "Needs approval" | "Needs your input" | "Failed" | "Idle";
export type ReaderState = { id: string; status: ReaderStatus };
type Level = DevicePreferences["screenReaderAnnouncements"];

// Use new events before the transcript folds tool rows. Never read thoughts, tool arguments or raw results.
export function detailSpeech(records: readonly SessionRecord[], level: Level, pending: { text: string }) {
  const spoken: string[] = [];
  const flush = () => {
    if (pending.text.trim()) spoken.push(pending.text.trim());
    pending.text = "";
  };
  for (const { event } of records) {
    if (level === "status" || event.type === "turn_start" || event.type === "replay") {
      pending.text = "";
      continue;
    }
    if (event.type === "agent_text") pending.text += event.text;
    if (
      event.type === "turn_end" ||
      event.type === "permission" ||
      event.type === "question" ||
      event.type === "tool_call"
    )
      flush();
    if (level === "everything" && event.type === "tool_call") spoken.push(event.title);
  }
  return spoken.join(". ");
}

export function useTurnDetail(id: string, level: Level) {
  const [detail, setDetail] = useState("");
  useEffect(() => {
    setDetail("");
    if (level === "status") return;
    const pending = { text: "" };
    return onRecords(id, (records) => {
      const speech = detailSpeech(records, level, pending);
      if (speech || records.some(({ event }) => event.type === "turn_start")) setDetail(speech);
    });
  }, [id, level]);
  return detail;
}

export function useBackgroundSpeech() {
  const [speech, setSpeech] = useState("");
  const timer = useRef<ReturnType<typeof setTimeout> | null>(null);
  useEffect(
    () => () => {
      if (timer.current) clearTimeout(timer.current);
    },
    [],
  );
  const announce = useCallback((message: string) => {
    if (timer.current) clearTimeout(timer.current);
    setSpeech("");
    timer.current = setTimeout(() => setSpeech(message), 50);
  }, []);
  return { speech, announce };
}
