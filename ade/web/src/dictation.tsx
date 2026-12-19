import { Button } from "@rokartur/ui/button";
import { IconMicrophone, IconPlayerStop } from "@tabler/icons-react";
import { useQuery } from "@tanstack/react-query";
import { useEffect, useRef, useState } from "react";
import { dictationAvailable, dictationStart, dictationStop } from "./ipc";

const BARS = 5;

type Props = {
  /** Called when dictation commits recognized text into the composer draft. */
  onTranscript: (text: string) => void;
  /** Called when dictation reports an error or clears it on start. */
  onError: (message: string | null) => void;
};

/** Mic button and live dictation pill (level meter + partial transcript). Hidden when dictation is unavailable. */
export function DictationControls({ onTranscript, onError }: Props) {
  const available = useQuery({
    queryKey: ["dictation-available"],
    queryFn: dictationAvailable,
    staleTime: 2_000,
    refetchOnWindowFocus: true,
  });
  const [active, setActive] = useState(false);
  const [partial, setPartial] = useState("");
  const [levels, setLevels] = useState<number[]>(() => Array<number>(BARS).fill(0));
  const activeRef = useRef(false);
  const callbacks = useRef({ onTranscript, onError });
  callbacks.current = { onTranscript, onError };

  useEffect(
    () => () => {
      if (activeRef.current) {
        activeRef.current = false;
        void dictationStop();
      }
    },
    [],
  );

  if (!available.data) return null;

  const toggle = async () => {
    if (activeRef.current) {
      await dictationStop();
      return;
    }
    callbacks.current.onError(null);
    setPartial("");
    setLevels(Array<number>(BARS).fill(0));
    activeRef.current = true;
    setActive(true);
    try {
      await dictationStart((event) => {
        switch (event.kind) {
          case "started":
            callbacks.current.onError(null);
            break;
          case "level":
            setLevels((prev) => [...prev.slice(1), Math.max(0, Math.min(1, event.level ?? 0))]);
            break;
          case "partial":
            setPartial(event.text);
            break;
          case "final":
            if (event.text.trim()) callbacks.current.onTranscript(event.text.trim());
            break;
          case "error":
            callbacks.current.onError(event.message);
            break;
          case "stopped":
            activeRef.current = false;
            setActive(false);
            setPartial("");
            setLevels(Array<number>(BARS).fill(0));
            break;
        }
      });
    } catch (error) {
      activeRef.current = false;
      setActive(false);
      setPartial("");
      callbacks.current.onError(String(error));
    }
  };

  return (
    <div className="flex items-center gap-1.5">
      {active && (
        <div
          role="status"
          aria-label="Dictation"
          className="border-border text-muted-foreground flex h-7 max-w-80 items-center gap-2 rounded-full border px-2.5 text-xs"
        >
          <span aria-label="Audio level" className="flex h-3.5 items-end gap-0.5">
            {levels.map((level, index) => (
              <span
                key={index}
                className="bg-primary w-0.5 rounded-full transition-[height] duration-75"
                style={{ height: `${Math.round(20 + level * 80)}%` }}
              />
            ))}
          </span>
          <span className="min-w-0 truncate">{partial || "Listening…"}</span>
        </div>
      )}
      <Button
        type="button"
        size="sm"
        className="size-7 p-0"
        variant={active ? "primary" : "ghost"}
        aria-label={active ? "Stop dictation" : "Dictate"}
        aria-pressed={active}
        onClick={() => void toggle()}
      >
        {active ? <IconPlayerStop className="size-4" /> : <IconMicrophone className="size-4" />}
      </Button>
    </div>
  );
}
