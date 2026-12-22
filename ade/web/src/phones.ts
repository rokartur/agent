// Phones and tablets are set aside for now: the Devices settings, the Device panel, captures of a device's screen and
// the welcome page's phone choice are drawn only while `AGENT_FEATURE_FLAGS` names `phones`. The app reads the flag
// (`features.rs`) and `launch` hands it over; nothing about phones shows until it has answered.
import { useSyncExternalStore } from "react";

let phones: boolean | undefined;
const listeners = new Set<() => void>();

/** Takes the app's answer. A launch that could not be read counts as off. */
export function setPhones(on: boolean) {
  phones = on;
  for (const listener of listeners) listener();
}

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};

const read = () => phones;

/** Whether the phone options are on; undefined until the app has said. */
export const usePhones = () => useSyncExternalStore(subscribe, read, read);
