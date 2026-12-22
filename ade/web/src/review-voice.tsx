import { useQuery } from "@tanstack/react-query";
import { insertText, matchesHotkey } from "@rokartur/ui/prompt-input";
import { SpeechProject } from "./speech-dictionary";
import { useContext, useEffect, useRef, useId, useState, type RefObject } from "react";
import { createPortal } from "react-dom";
import {
  DICTATION_SHORTCUT,
  LevelMeter,
  pressDictation,
  holdsVoice,
  startVoice,
  useVoice,
  VoiceButton,
} from "./dictation";
import { dictationAvailable } from "./media-ipc";
import { transcriptInsertion } from "./voice";

// The UI library owns the inline form. Only attach the microphone while its
// editor exists. Never send a late transcription to a different comment.
export function DiffVoice({ container }: { container: RefObject<HTMLDivElement | null> }) {
  const [field, setField] = useState<HTMLTextAreaElement | null>(null);
  useEffect(() => {
    const root = container.current;
    if (!root) return;
    const focus = (event: FocusEvent) => {
      const target = event.target;
      if (target instanceof HTMLTextAreaElement && target.closest("[data-slot=diff-review-composer]")) setField(target);
    };
    root.addEventListener("focusin", focus);
    return () => root.removeEventListener("focusin", focus);
  }, [container]);
  useEffect(() => {
    const root = container.current;
    if (!field || !root) return;
    const observer = new MutationObserver(() => {
      if (!root.contains(field)) setField(null);
    });
    observer.observe(root, { childList: true, subtree: true });
    return () => observer.disconnect();
  }, [field, container]);
  return field?.parentElement ? createPortal(<CommentVoice field={field} />, field.parentElement) : null;
}

export function CommentVoice({ field }: { field: HTMLTextAreaElement | null }) {
  const owner = useId();
  const project = useContext(SpeechProject);
  const { voice, mine, busy, state } = useVoice(owner);
  const available = useQuery({
    queryKey: ["dictation-available"],
    queryFn: () => dictationAvailable().catch(() => false),
    staleTime: 10000,
  });
  const toggle = () => {
    if (!field || !available.data || field.disabled || field.readOnly || busy) return;
    if (mine && voice.active()) {
      void voice.stop();
      return;
    }
    void startVoice(
      owner,
      "transcribe",
      {
        text: (text) => {
          if (!field.isConnected || !holdsVoice(owner)) return;
          const { value, selectionStart: start, selectionEnd: end } = field;
          const words = transcriptInsertion(value, start, end, text);
          if (words) insertText(field, words, start, end);
        },
        audio: () => {},
      },
      project,
    );
  };
  const latest = useRef(toggle);
  latest.current = toggle;
  useEffect(() => {
    if (!field || !available.data) return;
    const cancel = (e: KeyboardEvent) => {
      if (e.target === field && matchesHotkey(e, DICTATION_SHORTCUT)) {
        e.preventDefault();
        e.stopPropagation();
        pressDictation(e, latest.current);
        return;
      }
      if (e.key === "Escape" && holdsVoice(owner) && voice.active()) {
        e.preventDefault();
        e.stopPropagation();
        void voice.cancel();
      }
    };
    document.addEventListener("keydown", cancel, true);
    return () => {
      document.removeEventListener("keydown", cancel, true);
      if (holdsVoice(owner) && voice.active()) void voice.cancel();
    };
  }, [field, owner, voice, available.data]);
  if (!available.data || !field) return null;
  return (
    <div className="flex items-center">
      <VoiceButton busy={busy} phase={mine ? state.phase : "idle"} shortcut={DICTATION_SHORTCUT} onClick={toggle} />
      {mine && state.phase === "recording" && <LevelMeter levels={state.levels} />}
      {mine && state.error && (
        <span role="alert" className="text-xs text-danger">
          {state.error.message}
        </span>
      )}
    </div>
  );
}
