// Agent's icon on the appearance page: its mark or a bot's figure, the color, the eyes, and how near it stands. And the
// accent, which has the same colors.
import { useRef, type ReactNode } from "react";
import { eyeColor, eyesPicture, facePath } from "./app-icon-drawing";
import {
  bodyPicture,
  DISTANCES,
  ICON_TONES,
  iconOf,
  MOODS,
  partsOf,
  SHAPE_NAMES,
  TONE_NAMES,
  type AppIcon,
  type IconParts,
  type IconTone,
} from "./app-icons";
import { Choice, Ring, Row } from "./appearance-controls";
import { ACCENTS, type Accent } from "./appearance-model";
import { useTranslation } from "./internationalization";

const STEPS: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };
const TONE_LABEL: Partial<Record<IconTone, string>> = { white: "White on black", black: "Black on white" };
const capital = (name: string) => name[0]!.toUpperCase() + name.slice(1);
const labelOf = (tone: IconTone) => TONE_LABEL[tone] ?? capital(tone);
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
          {id === current && <Ring group={label} />}
          {children(id)}
        </button>
      ))}
    </div>
  );
}

const ANY_COLOR = { background: "conic-gradient(red, yellow, lime, aqua, blue, magenta, red)" };

export function AccentPicker({ current, choose }: { current: Accent; choose: (accent: Accent, name: string) => void }) {
  const t = useTranslation();
  return (
    <Radios
      label={t("Accent color")}
      options={ACCENTS}
      current={current}
      name={capital}
      choose={(accent) => choose(accent, capital(accent))}
    >
      {(accent) => <span className="appearance-icon-tone" style={accent === "auto" ? ANY_COLOR : paintOf(accent)} />}
    </Radios>
  );
}

export function AppIconPicker({
  current,
  choose,
}: {
  current: AppIcon;
  choose: (icon: AppIcon, name: string) => void;
}) {
  const t = useTranslation();
  const parts = partsOf(current);
  const change = (part: Partial<IconParts>) => {
    const next = { ...parts, ...part };
    choose(iconOf(next), `${capital(next.shape)}, ${labelOf(next.tone)}, ${next.mood}, ${next.distance}`);
  };
  return (
    <>
      <div className="appearance-row" data-stack="true">
        <Radios
          label={t("App icon")}
          options={SHAPE_NAMES}
          current={parts.shape}
          name={capital}
          choose={(shape) => change({ shape })}
        >
          {(shape) => (
            <span className="appearance-icon">
              <img src={bodyPicture({ ...parts, shape })} alt="" draggable={false} />
              <img src={eyesPicture({ ...parts, shape })} alt="" draggable={false} />
            </span>
          )}
        </Radios>
        <Radios
          label="App icon color"
          options={TONE_NAMES}
          current={parts.tone}
          name={labelOf}
          choose={(tone) => change({ tone })}
        >
          {(tone) => <span className="appearance-icon-tone" style={paintOf(tone)} />}
        </Radios>
        <Radios
          label="App icon eyes"
          options={MOODS}
          current={parts.mood}
          name={capital}
          choose={(mood) => change({ mood })}
        >
          {(mood) => (
            <svg className="appearance-icon-face" viewBox="-75 -75 150 150" style={paintOf(parts.tone)}>
              <path d={facePath(mood)} fill={eyeColor(parts.tone)} />
            </svg>
          )}
        </Radios>
      </div>
      <Row title="Distance" description="How near the figure stands.">
        <Choice
          label="App icon distance"
          options={DISTANCES.map((value) => ({ value, label: capital(value) }))}
          value={parts.distance}
          onChange={(distance) => change({ distance })}
        />
      </Row>
    </>
  );
}
