import { useState } from "react";
import { useDeviceState } from "./device-ipc";
import { threadSessions } from "./device-model";

type Placement = { openedAt: number | undefined; floating: boolean };

/** A device the user opens starts docked. A new device_open from the
 * agent floats over its own chat until the user docks or dismisses it. */
export function useDevicePresentation(thread: string | undefined) {
  const { data } = useDeviceState();
  const [choices, setChoices] = useState<Map<string, Placement>>(() => new Map());
  const latest = data && thread ? threadSessions(data, thread).at(-1) : undefined;
  const placement = thread ? choices.get(thread) : undefined;
  const floating = !!latest && (placement?.openedAt === latest.opened_at ? placement.floating : latest.by_agent);
  const position = (floating: boolean) => {
    if (thread) setChoices((previous) => new Map(previous).set(thread, { openedAt: latest?.opened_at, floating }));
  };
  return { floating, position };
}
