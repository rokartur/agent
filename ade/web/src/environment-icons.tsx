// The icons a computer can carry on this device.
import type { IconName } from "../icons";
import { Icon } from "./icon";

export const ENVIRONMENT_ICONS = ["laptop", "desktop", "server", "cloud", "terminal", "home", "box"] as const;
export type EnvironmentIconName = (typeof ENVIRONMENT_ICONS)[number];

const GLYPHS: Record<EnvironmentIconName, IconName> = {
  laptop: "laptop",
  desktop: "monitor",
  server: "hard-drive",
  cloud: "cloud",
  terminal: "square-terminal",
  home: "house",
  box: "package",
};

/** `name`'s icon, or the one its kind gets when none was picked. */
export function EnvironmentIcon({
  name,
  fallback,
  className,
}: {
  name: string;
  fallback: EnvironmentIconName;
  className?: string;
}) {
  const known = ENVIRONMENT_ICONS.find((icon) => icon === name);
  return <Icon name={GLYPHS[known ?? fallback]} className={className} />;
}
