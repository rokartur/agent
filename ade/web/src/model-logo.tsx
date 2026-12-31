import { brandOf } from "./usage-mark";
import { makerOf, modelProvider, type Choice } from "./composer-models";
import { Brand, Icon } from "./icon";

/** The marks that have a color of their own. */
const COLORS: Record<string, string> = {
  claude: "#d97757",
  deepseek: "#4d6bfe",
  gemini: "#4285f4",
  geminicli: "#4285f4",
  mistral: "#fa520f",
  qwen: "#615ced",
};

/** The mark of whose model this is, else the first letter of the provider's name. */
export function ModelLogo({ choice, size }: { choice: Choice; size: number }) {
  const provider = modelProvider(choice);
  const maker = makerOf(choice);
  const mark =
    provider === "antigravity" ? "gemini" : (brandOf(provider) ?? (maker === undefined ? undefined : brandOf(maker)));
  return (
    <span
      aria-hidden
      className="flex shrink-0 items-center justify-center font-medium uppercase"
      style={{ width: size, height: size, fontSize: size * 0.75, lineHeight: `${size}px`, color: mark && COLORS[mark] }}
    >
      {mark ? <Brand name={mark} className="size-full" /> : provider[0]}
    </span>
  );
}

/** A bolt for a speed over the standard one, two for the fastest. */
export function Bolts({ speed }: { speed: string }) {
  if (speed === "standard" || speed === "default") return null;
  return (
    <span aria-hidden className="flex shrink-0">
      <Icon name="zap" className="size-3" />
      {speed === "ultrafast" && <Icon name="zap" className="-ml-[5.4px] size-3" />}
    </span>
  );
}
