import { useCallback, useEffect, useRef, useState } from "react";

// The main thread and side chats share the window's speech queue.
let stopCurrent: (() => void) | undefined;

export function useReadAloud() {
  const [reading, setReading] = useState(false);
  const ownStop = useRef<() => void>(undefined);
  useEffect(() => () => ownStop.current?.(), []);

  const read = useCallback((text: string, report: (message: string) => void) => {
    stopCurrent?.();
    // Bound each utterance even for replies containing one very long line.
    const chunks = text.trim().match(/[\s\S]{1,2048}(?:\s+|$)|[\s\S]{1,2048}/gu);
    if (!chunks) return;
    let index = 0;
    let utterance: SpeechSynthesisUtterance;
    const finish = () => {
      ownStop.current = undefined;
      stopCurrent = undefined;
      setReading(false);
    };
    const stop = () => {
      utterance.onend = null;
      utterance.onerror = null;
      finish();
      window.speechSynthesis.cancel();
    };
    const speak = () => {
      utterance = new SpeechSynthesisUtterance(chunks[index++]!);
      utterance.onend = () => {
        if (index < chunks.length) speak();
        else finish();
      };
      utterance.onerror = (event) => {
        finish();
        if (event.error !== "interrupted" && event.error !== "canceled") report(`Read aloud stopped: ${event.error}`);
      };
      window.speechSynthesis.speak(utterance);
    };
    ownStop.current = stopCurrent = stop;
    setReading(true);
    speak();
  }, []);
  return { reading, read, stop: () => ownStop.current?.() };
}
