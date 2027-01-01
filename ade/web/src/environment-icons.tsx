// The icons a computer can carry on this device.
import { motionTokens } from "@rokartur/ui/motion";
import { motion } from "motion/react";
import { useId } from "react";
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

/** The icons as tiles to pick one from; an empty name is the icon of the computer's kind. */
export function EnvironmentIconPicker({
  value,
  icons = ["", ...ENVIRONMENT_ICONS],
  fallback,
  disabled,
  onChange,
}: {
  value: string;
  icons?: readonly string[];
  fallback: EnvironmentIconName;
  disabled?: boolean;
  onChange: (name: string) => void;
}) {
  const light = useId();
  const focusable = Math.max(0, icons.indexOf(value));
  return (
    <div role="radiogroup" aria-label="Icon" className="flex flex-wrap gap-1">
      {icons.map((name, index) => (
        <button
          key={name || "default"}
          type="button"
          role="radio"
          aria-checked={value === name}
          aria-label={name || "Default icon"}
          disabled={disabled}
          tabIndex={index === focusable ? 0 : -1}
          onClick={() => onChange(name)}
          onKeyDown={(event) => {
            const { key } = event;
            if (key !== "ArrowLeft" && key !== "ArrowRight" && key !== "ArrowUp" && key !== "ArrowDown") return;
            event.preventDefault();
            const step = key === "ArrowLeft" || key === "ArrowUp" ? -1 : 1;
            const next = (index + step + icons.length) % icons.length;
            event.currentTarget.parentElement?.querySelectorAll<HTMLButtonElement>('[role="radio"]')[next]?.focus();
            onChange(icons[next]!);
          }}
          className="relative isolate grid size-control-md place-items-center rounded-control text-secondary press hover:bg-hover hover:text-foreground aria-checked:text-accent-ink"
        >
          {value === name && (
            <motion.span
              aria-hidden
              layoutId={light}
              transition={motionTokens.spring.snappy}
              className="absolute inset-0 -z-1 rounded-control border border-accent-ink bg-accent-subtle"
            />
          )}
          <EnvironmentIcon name={name} fallback={fallback} />
        </button>
      ))}
    </div>
  );
}
