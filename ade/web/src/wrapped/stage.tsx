// The screen of a slide, and the share card with what to do with it, after T3 Code at 3f4e5a2 (MIT, public/licenses/t3-code-MIT.txt).
import { T, useGT } from "./gt";
import { type CSSProperties, type ReactNode, useEffect, useRef, useState } from "react";

import { isMac } from "../browser-keys";
import { Icon } from "../icon";
import { still } from "../motion";
import { StoryButton } from "./story-button";
import { CARD_INSET, type CardFrame, exportFilename, fit, measure, type Scene } from "./scene";

/* The height of Button's `touch` size, and the least width of a control in the grid. */
const TOUCH = 44;
export const FRAME_PAIR_WIDTH = 2 * TOUCH + 2;
const MIN_GRID_WIDTH = 2 * TOUCH + FRAME_PAIR_WIDTH + 2 * 8;

export const clamp = (lo: number, v: number, hi: number) => Math.min(hi, Math.max(lo, v));
export const cssVars = (vars: Record<string, string | number>): CSSProperties => vars as unknown as CSSProperties;
export const d = (ms: number): CSSProperties => cssVars({ "--d": `${ms}ms` });

/** The screen, and the sizes slides take from it. */
export interface Vp {
  readonly w: number;
  readonly h: number;
  readonly m: number;
  readonly portrait: boolean;
  /** Where a slide's sentence starts: below the window buttons or the status bar. */
  readonly top: number;
}

export function metrics(w: number, h: number): Vp {
  const portrait = w < h;
  return {
    w,
    h,
    portrait,
    m: clamp(24, w * 0.044, 88),
    top: Math.round(portrait ? clamp(40, h * 0.074, 80) : isMac() ? clamp(54, h * 0.08, 92) : clamp(34, h * 0.07, 80)),
  };
}

const CTL_H = 36;
const TBTN = 48;

export const transportBottom = (h: number) => clamp(14, h * 0.03, 28);

/** The size of the sentence over the card. */
const captionSize = ({ w, h, portrait }: Vp) =>
  Math.round(portrait ? clamp(26, w * 0.082, 52) : clamp(26, Math.min(w * 0.032, h * 0.062), 60));

export function finaleLayout(v: Vp) {
  const { w, h, m, portrait } = v;
  const bar = !portrait && w >= 820;
  const gap = Math.round(clamp(10, h * 0.018, 18));
  const controlsBottom = transportBottom(h);
  const top = Math.round((isMac() ? 40 : clamp(16, h * 0.032, 34)) + gap + captionSize(v) * 1.1 + gap);
  const ctlGap = 10;
  const bottom = Math.round(controlsBottom + ctlGap + (bar ? TOUCH : TOUCH * 2 + 8 + 4));
  const side = portrait ? 16 : m;
  const card = portrait ? CARD_INSET.port : CARD_INSET.land;
  const aspect = card.width / card.height;
  const cw = Math.max(120, Math.floor(Math.min(w - 2 * side, (h - top - bottom) * aspect)));
  const ch = portrait ? cw / aspect : Math.round(cw / aspect);
  const cx = (w - cw) / 2;
  const cy = Math.round(top + (h - top - bottom - ch) / 2);
  const edge = portrait ? cx + (cw * card.pad) / card.width : Math.round(Math.max(side, Math.min(cx, w / 2 - 420)));
  return { bar, cw, ch, cx, cy, edge, ctlBottom: Math.round(controlsBottom + (TBTN - CTL_H) / 2) };
}

export function smoothPath(pts: readonly (readonly [number, number])[]): string {
  // Between a steep fall and a flat stretch the curve would swing below its lowest point.
  const lowest = Math.max(...pts.map(([, y]) => y));
  const y = (value: number) => Math.min(value, lowest).toFixed(1);
  let out = `M${pts[0]![0]},${pts[0]![1]}`;
  for (let i = 0; i < pts.length - 1; i++) {
    const p0 = pts[Math.max(0, i - 1)]!;
    const p1 = pts[i]!;
    const p2 = pts[i + 1]!;
    const p3 = pts[Math.min(pts.length - 1, i + 2)]!;
    out += ` C${(p1[0] + (p2[0] - p0[0]) / 6).toFixed(1)},${y(p1[1] + (p2[1] - p0[1]) / 6)} ${(
      p2[0] -
      (p3[0] - p1[0]) / 6
    ).toFixed(1)},${y(p2[1] - (p3[1] - p1[1]) / 6)} ${p2[0].toFixed(1)},${p2[1].toFixed(1)}`;
  }
  return out;
}

function SceneSvg({ scene, id, label }: { readonly scene: Scene; readonly id: string; readonly label: string }) {
  const nodes: ReactNode[] = [];
  for (let i = 0; i < scene.prims.length; i++) {
    const p = scene.prims[i]!;
    const key = `${id}-p-${i}`;
    if (p.k === "rect") {
      nodes.push(
        <rect
          key={key}
          x={p.x}
          y={p.y}
          width={p.w}
          height={p.h}
          rx={Math.max(0, Math.min(p.r, p.w / 2, p.h / 2))}
          fill={p.fill}
        />,
      );
    } else if (p.k === "mark") {
      nodes.push(
        <g
          key={key}
          fill={p.fill}
          transform={`translate(${p.x} ${p.y}) scale(${p.scale}) translate(${-p.mark.x} ${-p.mark.y})`}
        >
          {p.mark.paths.map((path) => (
            <path key={path.d} {...path} />
          ))}
        </g>,
      );
    } else {
      nodes.push(
        <text
          key={key}
          x={p.x}
          y={p.y}
          fill={p.fill}
          fontSize={p.size}
          fontWeight={p.weight}
          letterSpacing={p.track * p.size}
          textAnchor={p.anchor}
        >
          {p.s}
        </text>,
      );
    }
  }
  return (
    <svg
      viewBox={`0 0 ${scene.W} ${scene.H}`}
      role="img"
      aria-label={label}
      /* WebKit otherwise widens small text after layout has measured it at full size. */
      textRendering="geometricPrecision"
    >
      {nodes}
    </svg>
  );
}

export function prefersReducedMotion(): boolean {
  return still() || window.matchMedia("(prefers-reduced-motion: reduce)").matches;
}

/** The share card with everything to do with it: frame, copy, save, back and replay. */
export function CardStage({
  year,
  vp,
  scene,
  caption,
  frame,
  setFrame,
  exportPng,
  onBack,
  onReplay,
  onClose,
}: {
  readonly year: number;
  readonly vp: Vp;
  readonly scene: Scene;
  /** A sentence over the card. It is not part of the picture. */
  readonly caption: string;
  readonly frame: CardFrame;
  readonly setFrame: (next: CardFrame) => void;
  readonly exportPng: () => Promise<Blob>;
  readonly onBack: () => void;
  readonly onReplay: () => void;
  readonly onClose: () => void;
}) {
  const gt = useGT();
  const { w, portrait } = vp;
  const { bar, cw, ch, cx, cy, edge, ctlBottom } = finaleLayout(vp);
  const [note, setNote] = useState<{ action: "copy" | "save"; ok: boolean } | null>(null);
  const [busy, setBusy] = useState(false);
  const noteTimer = useRef(0);
  useEffect(() => () => window.clearTimeout(noteTimer.current), []);

  const run = async (action: "copy" | "save", work: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    const ok = await work().then(
      () => true,
      () => false,
    );
    setBusy(false);
    window.clearTimeout(noteTimer.current);
    setNote({ action, ok });
    noteTimer.current = window.setTimeout(() => setNote(null), 1800);
  };
  const save = () =>
    run("save", async () => {
      const png = await exportPng();
      const url = URL.createObjectURL(png);
      const link = Object.assign(document.createElement("a"), {
        href: url,
        download: exportFilename(year),
      });
      document.body.append(link);
      link.click();
      link.remove();
      window.setTimeout(() => URL.revokeObjectURL(url), 60_000);
    });
  const copyImage = () =>
    run("copy", async () => {
      // Safari only takes a clipboard write whose blob is still a promise inside the click.
      const png = exportPng();
      try {
        await navigator.clipboard.write([new ClipboardItem({ "image/png": png })]);
      } catch {
        await navigator.clipboard.write([new ClipboardItem({ "image/png": await png })]);
      }
    });

  const gridEdge = portrait ? Math.min(edge, (w - MIN_GRID_WIDTH) / 2) : cx;
  const saveLabel = bar ? gt`Save PNG` : gt`Save`;
  const copyLabel = bar ? gt`Copy Image` : gt`Copy`;
  // On a narrow phone, long words leave icons alone.
  const widest = Math.max(...[gt`Close`, copyLabel, saveLabel].map((label) => 42 + measure(label, 13, 500, 0)));
  const iconsOnly = !bar && widest * 3 + 16 > w - 2 * gridEdge;
  const size = bar ? "lg" : "touch";
  const said = (action: "copy" | "save", label: string) =>
    note?.action === action
      ? note.ok
        ? action === "copy"
          ? gt`Copied`
          : gt`Saved`
        : gt`Failed`
      : iconsOnly
        ? null
        : label;

  const close = (
    <StoryButton size={size} onClick={onClose}>
      <T>Close</T>
    </StoryButton>
  );
  const frames = (
    <div className="hz-themes" role="group" aria-label={gt`Card frame`}>
      {(
        [
          ["dark", "#0B0D12", gt`Dark|card`],
          ["light", "#F4F2EC", gt`Light|card`],
        ] as const
      ).map(([id, swatch, label]) => (
        <button key={id} type="button" aria-label={label} aria-pressed={frame === id} onClick={() => setFrame(id)}>
          <span className="hz-swatch" style={{ background: swatch }} />
          {bar ? label : null}
        </button>
      ))}
    </div>
  );
  const copy = (
    <StoryButton size={size} aria-label={gt`Copy Image`} onClick={() => void copyImage()}>
      <Icon name="copy" />
      {said("copy", copyLabel)}
    </StoryButton>
  );
  const saveButton = (
    <StoryButton size={size} aria-label={saveLabel} onClick={() => void save()}>
      <Icon name="download" />
      {said("save", saveLabel)}
    </StoryButton>
  );

  return (
    <div className="hz-stage">
      <h2
        className="hz-abs"
        style={{
          left: cx,
          width: cw,
          top: cy - captionSize(vp) * 1.1 - Math.round(clamp(10, vp.h * 0.018, 18)),
          margin: 0,
          fontSize: fit(caption, captionSize(vp), 700, -0.05, cw),
          fontWeight: 700,
          lineHeight: 1.1,
          letterSpacing: "-0.05em",
          whiteSpace: "nowrap",
        }}
      >
        <span className="hz-mask">
          <span className="hz-up" style={d(260)}>
            {caption}
          </span>
        </span>
      </h2>
      <div className="hz-card-wrap" style={{ left: cx, top: cy }}>
        <div className="hz-card" style={{ width: cw, height: ch, borderRadius: 24 }}>
          <SceneSvg
            scene={scene}
            id={`card-${portrait ? "port" : "land"}-${frame}`}
            label={gt`Agent Wrapped ${{ year }} share card`}
          />
        </div>
      </div>
      {bar ? (
        <>
          <div className="hz-ctl-row hz-fade" style={{ left: edge, bottom: ctlBottom, ...d(620) }}>
            {close}
            {frames}
          </div>
          <div className="hz-ctl-row hz-fade" style={{ right: edge, bottom: ctlBottom, ...d(700) }}>
            {copy}
            {saveButton}
          </div>
        </>
      ) : (
        <div className="hz-ctl-grid hz-fade" style={{ left: gridEdge, right: gridEdge, top: cy + ch + 10, ...d(620) }}>
          <div className="hz-ctl-actions">
            {close}
            {copy}
            {saveButton}
          </div>
          <StoryButton size={size} aria-label={gt`Previous`} onClick={onBack}>
            <Icon name="chevron-left" />
            {iconsOnly ? null : <T>Back</T>}
          </StoryButton>
          {frames}
          <StoryButton size={size} aria-label={gt`Replay`} onClick={onReplay}>
            {iconsOnly ? null : <T>Replay</T>}
            <Icon name="rotate-cw" />
          </StoryButton>
        </div>
      )}
    </div>
  );
}

/** A dialog opened over Wrapped keeps its own keys. */
export const isKeyForDialog = ({ target }: KeyboardEvent) => {
  const dialog = target instanceof Element && target.closest('[role="dialog"], [role="alertdialog"], dialog');
  return !!dialog && dialog.querySelector("[data-wrapped]") === null;
};
