import { useQuery } from "@tanstack/react-query";
import { cn } from "cn";
import { useDeviceState } from "./device-ipc";
import { threadSessions } from "./device-model";
import { forgeLinks } from "./forge-ipc";
import type { ForgeItemRef } from "./forge-tab-item";
import { Icon } from "./icon";
import { linkMark } from "./thread-links-model";

/** A pull request or an issue in the color of its state, once it is linked to the thread. */
export function ItemMark({ session, item }: { session: string; item: ForgeItemRef }) {
  const links = useQuery({ queryKey: ["forge-links", session], queryFn: () => forgeLinks(session) });
  const pull = item.kind === "pull_requests";
  const link = links.data?.find((link) => link.number === item.number && (link.kind === "pr") === pull);
  if (!link) return <Icon className="size-3" name={pull ? "git-pull-request" : "circle-dot"} />;
  const [icon, tone] = linkMark(link);
  return <Icon className={cn("size-3", tone)} name={icon} />;
}

const PLATFORMS = { ios: "apple-logo", android: "android-logo" } as const;

/** The maker of the device the thread shows, a phone while it shows none. */
export function DeviceMark({ thread }: { thread?: string }) {
  const state = useDeviceState();
  const open = state.data && thread ? threadSessions(state.data, thread).at(-1) : undefined;
  return <Icon className="size-3" name={open ? PLATFORMS[open.platform] : "smartphone"} />;
}
