import { useEffect, useRef, useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { invoke } from "@tauri-apps/api/core";
import { settingsView } from "./ipc";

/** An offer belongs only to the uninterrupted draft following a successful user turn. Never enqueue it. */
export function usePromptSuggestion(id: string, text: string, working: boolean) {
  const [offer, setOffer] = useState<string | null>(null);
  const revision = useRef(0);
  // Observe edits to an open settings page without loading the complete schema in each composer.
  const setting = useQuery({
    queryKey: ["settings", null],
    queryFn: () => settingsView(null),
    enabled: false,
    select: (view) =>
      view.pages.flatMap((page) => page.fields).find((field) => field.path[0] === "promptSuggestionsEnabled")?.value !==
      false,
  });
  const clear = () => {
    revision.current++;
    setOffer(null);
  };
  useEffect(() => {
    if (text || setting.data === false) clear();
  }, [text, setting.data]);
  useEffect(
    () => () => {
      revision.current++;
    },
    [id],
  );
  // A turn someone else starts, such as a terminal of the same session, leaves the offer without its answer.
  useEffect(() => {
    if (working) setOffer(null);
  }, [working]);
  const start = () => {
    clear();
    const turn = revision.current;
    return (sent: string) => {
      if (turn !== revision.current || setting.data === false) return;
      void invoke<string | null>("prompt_suggestion", { id }).then(
        (value) => {
          if (revision.current === turn && value && value.toLowerCase() !== sent.trim().toLowerCase()) setOffer(value);
        },
        () => undefined,
      );
    };
  };
  return { offer: setting.data === false ? null : offer, clear, start };
}
