// The icons a computer can carry on this device. Drawn here as plain strokes, so the page needs neither icon set.
import type { ReactNode } from "react";

export const ENVIRONMENT_ICONS = ["laptop", "desktop", "server", "cloud", "terminal", "home", "box"] as const;
export type EnvironmentIconName = (typeof ENVIRONMENT_ICONS)[number];

const SHAPES: Record<EnvironmentIconName, ReactNode> = {
  laptop: (
    <>
      <rect x="4" y="5" width="16" height="10" rx="1.5" />
      <path d="M2 19h20" />
    </>
  ),
  desktop: (
    <>
      <rect x="3" y="4" width="18" height="12" rx="1.5" />
      <path d="M9 20h6M12 16v4" />
    </>
  ),
  server: (
    <>
      <rect x="3" y="4" width="18" height="7" rx="1.5" />
      <rect x="3" y="13" width="18" height="7" rx="1.5" />
      <path d="M7 7.5h.01M7 16.5h.01" />
    </>
  ),
  cloud: <path d="M7 18a4 4 0 0 1-.6-7.96A6 6 0 0 1 18 9.5a4.25 4.25 0 0 1-.5 8.5z" />,
  terminal: (
    <>
      <rect x="3" y="4" width="18" height="16" rx="1.5" />
      <path d="m7 9 3 3-3 3M13 15h4" />
    </>
  ),
  home: <path d="M4 11 12 4l8 7v8a1 1 0 0 1-1 1h-4v-6H9v6H5a1 1 0 0 1-1-1z" />,
  box: (
    <>
      <path d="M12 3 4 7v10l8 4 8-4V7z" />
      <path d="m4 7 8 4 8-4M12 11v10" />
    </>
  ),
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
  const shape =
    SHAPES[(ENVIRONMENT_ICONS as readonly string[]).includes(name) ? (name as EnvironmentIconName) : fallback];
  return (
    <svg
      aria-hidden
      viewBox="0 0 24 24"
      fill="none"
      stroke="currentColor"
      strokeWidth="1.6"
      strokeLinecap="round"
      strokeLinejoin="round"
      className={className ?? "size-4 flex-none"}
    >
      {shape}
    </svg>
  );
}
