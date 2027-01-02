// The backgrounds of an empty session on the appearance page: one card for each picture, and one for none.
import { useRef } from "react";
import { Ring } from "./appearance-controls";
import type { Backdrop as Choice } from "./appearance-model";
import { Backdrop } from "./backdrop";
import { BACKDROPS, SCENE_IDS } from "./backdrops";
import { msg, useTranslation } from "./internationalization";

const CARDS: readonly { id: Choice; name: string }[] = [
  { id: "none", name: msg("None") },
  ...SCENE_IDS.map((id) => ({ id, name: BACKDROPS[id] })),
];
const STEPS: Record<string, number> = { ArrowRight: 1, ArrowDown: 1, ArrowLeft: -1, ArrowUp: -1 };

export function BackdropCards({ current, choose }: { current: Choice; choose: (id: Choice, name: string) => void }) {
  const t = useTranslation();
  const group = useRef<HTMLDivElement>(null);
  return (
    <div ref={group} className="appearance-backdrops" role="radiogroup" aria-label={t("New thread background")}>
      {CARDS.map(({ id, name }, index) => (
        <button
          key={id}
          type="button"
          role="radio"
          aria-checked={id === current}
          tabIndex={id === current ? 0 : -1}
          className="appearance-backdrop press"
          data-backdrop-id={id}
          onClick={() => choose(id, t(name))}
          onKeyDown={(event) => {
            const step = STEPS[event.key];
            if (!step) return;
            event.preventDefault();
            const cards = group.current?.querySelectorAll<HTMLButtonElement>('[role="radio"]');
            cards?.[(index + step + CARDS.length) % CARDS.length]?.focus();
          }}
        >
          {id === current && <Ring group="backdrop" />}
          <span className="appearance-backdrop-picture" aria-hidden="true">
            {id !== "none" && <Backdrop scene={id} cell={0.5} />}
          </span>
          <span>{t(name)}</span>
        </button>
      ))}
    </div>
  );
}
