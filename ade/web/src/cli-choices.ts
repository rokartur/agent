import { msg, type Translate } from "./internationalization";

const NAMES: Readonly<Record<string, string>> = {
  auto: msg("Auto"),
  off: msg("Off"),
  default: msg("Default"),
  never: msg("Never"),
  both: msg("Both"),
  dark: msg("Dark"),
  light: msg("Light"),
  "dark-daltonized": msg("Dark daltonized"),
  "light-daltonized": msg("Light daltonized"),
  ansi: msg("ANSI colors"),
  star: msg("Star"),
  fill: msg("Fill"),
  radar: msg("Radar"),
  arc: msg("Arc"),
  diamond: msg("Diamond"),
  flower: msg("Flower"),
  scanner: msg("Scanner"),
  braille: msg("Braille"),
  equalizer: msg("Equalizer"),
  rainbow: msg("Rainbow"),
  run: msg("Consecutive calls"),
  turn: msg("Whole turn"),
  bash: "Git Bash",
  pwsh: "PowerShell 7",
  powershell: "Windows PowerShell 5.1",
  cmd: msg("Command Prompt"),
  normal: msg("Normal"),
  vim: "Vim",
  lite: msg("Lite"),
  full: msg("Full"),
  wenyan: "Wenyan",
  minimal: msg("Minimal"),
  low: msg("Low"),
  medium: msg("Medium"),
  high: msg("High"),
  xhigh: msg("Extra High"),
  max: msg("Max"),
  ultra: msg("Ultra"),
  persistent: msg("Persistent"),
  standard: msg("Standard"),
  fast: msg("Fast"),
  ultrafast: msg("Ultrafast"),
  "5m": msg("5 minutes"),
  "1h": msg("1 hour"),
  "24h": msg("24 hours"),
  "3d": msg("3 days"),
  "7d": msg("7 days"),
  "14d": msg("14 days"),
  "30d": msg("30 days"),
  "least-used": msg("Least used"),
  block: msg("Block the request"),
  "other-provider": msg("Another provider"),
};

/** What the CLI calls a choice in its settings.json, as people read it. */
export function choiceName(value: string, t: Translate) {
  if (Object.hasOwn(NAMES, value)) return t(NAMES[value]!);
  if (/^[a-z][a-z0-9.-]*$/u.test(value))
    return value
      .split(/[-.]/u)
      .map((word) => word.charAt(0).toUpperCase() + word.slice(1))
      .join(" ");
  return t(value);
}
