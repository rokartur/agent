// The accent on the appearance page: it has the colors of the app icon's figures, which the desktop app chooses in
// `ui/appearance/icon_picker.rs`.
import { useRef, type ReactNode } from "react";
import { ICON_TONES, type IconTone } from "./app-icons";
import { ACCENTS, type Accent } from "./appearance-model";

const STEPS: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };
const capital = (name: string) => name[0]!.toUpperCase() + name.slice(1);
const paintOf = (tone: IconTone) => ({ background: `linear-gradient(${ICON_TONES[tone].join(", ")})` });

function Radios<Id extends string>({
  label,
  options,
  current,
  name,
  choose,
  children,
}: {
  label: string;
  options: readonly Id[];
  current: Id;
  name: (id: Id) => string;
  choose: (id: Id) => void;
  children: (id: Id) => ReactNode;
}) {
  const group = useRef<HTMLDivElement>(null);
  return (
    <div ref={group} className="appearance-icons" role="radiogroup" aria-label={label}>
      {options.map((id, index) => (
        <button
          key={id}
          type="button"
          role="radio"
          aria-label={name(id)}
          title={name(id)}
          aria-checked={id === current}
          tabIndex={id === current ? 0 : -1}
          onClick={() => choose(id)}
          onKeyDown={(event) => {
            const step = STEPS[event.key];
            if (!step) return;
            event.preventDefault();
            const radios = group.current?.querySelectorAll<HTMLButtonElement>('[role="radio"]');
            radios?.[(index + step + options.length) % options.length]?.focus();
          }}
        >
          {children(id)}
        </button>
      ))}
    </div>
  );
}

const ANY_COLOR = { background: "conic-gradient(red, yellow, lime, aqua, blue, magenta, red)" };

export function AccentPicker({ current, choose }: { current: Accent; choose: (accent: Accent, name: string) => void }) {
  return (
    <Radios
      label="Accent color"
      options={ACCENTS}
      current={current}
      name={capital}
      choose={(accent) => choose(accent, capital(accent))}
    >
      {(accent) => <span className="appearance-icon-tone" style={accent === "auto" ? ANY_COLOR : paintOf(accent)} />}
    </Radios>
  );
}
