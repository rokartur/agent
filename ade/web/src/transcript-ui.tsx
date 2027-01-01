import { Markdown } from "@rokartur/ui/markdown";
import type { ReactNode } from "react";

// Match cli/src/tui/ui_block.rs. Validate the whole tree before returning JSX so a bad
// descendant leaves the original fence available for copying.
export function renderUiBlock(source: string, fallback: ReactNode) {
  if (source.length > 128_000) return fallback;
  try {
    return (
      <div data-ui-block="" className="min-w-0 space-y-2 wrap-anywhere tabular-nums">
        {draw(JSON.parse(source), 0)}
      </div>
    );
  } catch (error) {
    if (!(error instanceof InvalidBlock)) return fallback;
    return (
      <div>
        {fallback}
        <p className="text-sm text-warning">ui block: {error.message}</p>
      </div>
    );
  }
}

class InvalidBlock extends Error {}
function check(condition: unknown, message: string): asserts condition {
  if (!condition) throw new InvalidBlock(message);
}
function numeric(value: unknown): value is number {
  return typeof value === "number" && Number.isFinite(value);
}
function cell(value: unknown): string {
  return typeof value === "string" ? value : JSON.stringify(value);
}

function draw(value: unknown, depth: number): ReactNode {
  check(depth < 32, "too many nested nodes");
  const node: Record<string, unknown> = Array.isArray(value)
    ? { col: value }
    : typeof value === "object" && value !== null
      ? (value as Record<string, unknown>)
      : {};
  const title = typeof node.title === "string" ? node.title : "";
  const label = typeof node.label === "string" ? node.label : "";
  let content: ReactNode;
  if ("col" in node || "row" in node) {
    const key = "col" in node ? "col" : "row";
    const children = node[key];
    check(Array.isArray(children), "`" + key + "` takes an array of nodes");
    // All columns collapse together when their equal share drops below 20 characters.
    const share = "calc((100cqi + 1rem) / " + Math.max(1, children.length) + " - 1rem)";
    content = (
      <div style={{ containerType: "inline-size" }}>
        <div data-ui-layout={key} className={key === "row" ? "flex flex-wrap gap-4" : "space-y-2"}>
          {children.map((child, i) => (
            <div
              key={i}
              className="min-w-0 grow"
              style={key === "row" ? { flexBasis: "clamp(0px, (20ch - " + share + ") * 10000, 100%)" } : undefined}
            >
              {draw(child, depth + 1)}
            </div>
          ))}
        </div>
      </div>
    );
  } else if ("text" in node) {
    check(typeof node.text === "string", "`text` takes a Markdown string");
    content = <Markdown text={node.text} smooth={false} />;
  } else if ("stat" in node) {
    check(numeric(node.stat) || typeof node.stat === "string", "`stat` takes a number or a string");
    const delta = typeof node.delta === "string" ? node.delta : "";
    content = (
      <div>
        <strong className="block text-lg">{node.stat}</strong>
        <span className="text-secondary">{label}</span>{" "}
        <span className={/^[-−]/.test(delta) ? "text-danger" : "text-success"}>{delta}</span>
      </div>
    );
  } else if ("progress" in node) {
    check(numeric(node.progress), "`progress` takes a fraction from 0 to 1");
    const fraction = Math.max(0, Math.min(1, node.progress));
    content = (
      <label className="flex items-center gap-2">
        {label}
        <span
          role="progressbar"
          aria-valuenow={Math.round(fraction * 100)}
          className="h-1 min-w-0 flex-1 overflow-hidden rounded-full bg-control-track"
        >
          <span className="block h-full rounded-full bg-accent" style={{ width: `${fraction * 100}%` }} />
        </span>
        {Math.round(fraction * 100)}%
      </label>
    );
  } else if ("spark" in node) {
    const values = node.spark;
    check(Array.isArray(values) && values.every(numeric), "`spark` takes an array of numbers");
    check(values.length, "`spark` takes at least one number");
    const low = Math.min(...values),
      span = Math.max(...values) - low || 1;
    content = (
      <div className="flex items-center gap-2">
        {label}
        <span className="truncate font-mono text-tone-sky" dir="rtl" aria-label={values.join(", ")}>
          {values.map((v) => "▁▂▃▄▅▆▇█"[Math.round((7 * (v - low)) / span)]).join("")}
        </span>
        {values.at(-1)}
      </div>
    );
  } else if ("timeline" in node) {
    check(Array.isArray(node.timeline) && node.timeline.length, "`timeline` takes at least one row");
    const phases = node.timeline.map((row) => {
      check(
        Array.isArray(row) && row.length === 3 && numeric(row[1]) && numeric(row[2]),
        "a timeline row is [label, start, end]",
      );
      check(row[2] >= row[1], "a timeline row ends before it starts: " + cell(row));
      return { name: cell(row[0]), start: row[1], end: row[2] };
    });
    const low = Math.min(...phases.map((p) => p.start)),
      span = Math.max(...phases.map((p) => p.end)) - low || 1;
    content = (
      <div className="grid grid-cols-[fit-content(33%)_1fr_auto] items-center gap-2">
        {phases.map(({ name, start, end }, i) => (
          <div className="contents" key={i}>
            <span>{name}</span>
            <div className="bg-secondary">
              <div
                className="h-2 min-w-px rounded-full bg-tone-sky"
                style={{ marginLeft: (100 * (start - low)) / span + "%", width: (100 * (end - start)) / span + "%" }}
              />
            </div>
            <span>
              {start} – {end}
            </span>
          </div>
        ))}
      </div>
    );
  } else if ("chart" in node) {
    content = chart(node.chart, node.form ?? "columns");
  } else {
    throw new InvalidBlock("unknown node " + cell(value).slice(0, 60));
  }
  return title ? (
    <div>
      <strong>{title}</strong>
      <div className="mt-1 pl-3">{content}</div>
    </div>
  ) : (
    content
  );
}

const tones = ["sky", "amber", "green", "orchid", "rose", "teal"];
const color = (i: number) => "var(--color-tone-" + tones[i % tones.length] + ")";

function chart(input: unknown, form: unknown) {
  check(Array.isArray(input) && input.length >= 2, "`chart` takes a header row and at least one row of values");
  const [header, ...rows] = input;
  check(Array.isArray(header) && header.length >= 2, "a chart's header is an array of names");
  check(rows.length * (header.length - 1) <= 4096, "too many chart values");
  check(
    form === "columns" || form === "bars" || form === "line" || form === "heatmap",
    "unknown chart form `" + cell(form) + "`, use `columns`, `bars`, `line` or `heatmap`",
  );
  const names = header.slice(1).map(cell);
  const data = rows.map((row) => {
    check(Array.isArray(row), "each chart row is an array");
    return {
      label: cell(row[0] ?? ""),
      values: names.map((_, i) => {
        const v: unknown = row[i + 1] ?? 0;
        check(numeric(v), "chart values are numbers, not " + cell(v));
        return v;
      }),
    };
  });
  const values = data.flatMap((d) => d.values);
  const low = Math.min(0, ...values),
    high = Math.max(0, ...values),
    span = high - low || 1;
  const ratio = (v: number) => (v - low) / span;
  const heat = form === "heatmap";
  const bars = form === "bars";
  const step = Math.max(56, names.length * 12);
  const width = bars ? 360 : step * data.length;
  const height = bars ? step * data.length : 144;
  const center = (i: number) => (i + 0.5) * step;
  const y = (v: number) => height * (1 - ratio(v));
  const thickness = (step * 0.75) / names.length;
  return (
    <figure data-ui-chart={form} className="min-w-0 overflow-auto">
      {!heat && (
        <>
          <figcaption className="flex flex-wrap gap-3 text-xs">
            {names.map((name, i) => (
              <span key={i}>
                <span className="mr-1 inline-block size-2 rounded-full" style={{ background: color(i) }} />
                {name}
              </span>
            ))}
          </figcaption>
          <svg aria-hidden="true" width={width + 100} height={height + 42} className="mx-auto block text-xs">
            <g transform="translate(80 14)" fill="currentColor">
              <line
                stroke="currentColor"
                opacity=".4"
                x1={bars ? width * ratio(0) : 0}
                x2={bars ? width * ratio(0) : width}
                y1={bars ? 0 : y(0)}
                y2={bars ? height : y(0)}
              />
              {[low, high].map((v, i) => (
                <text
                  key={i}
                  x={bars ? width * ratio(v) : -8}
                  y={bars ? height + 16 : y(v)}
                  textAnchor={bars ? "middle" : "end"}
                >
                  {v}
                </text>
              ))}
              {data.map(({ label }, i) => (
                <text
                  key={i}
                  x={bars ? -8 : center(i)}
                  y={bars ? center(i) : height + 16}
                  textAnchor={bars ? "end" : "middle"}
                >
                  <title>{label}</title>
                  {label.length > 8 ? label.slice(0, 7) + "…" : label}
                </text>
              ))}
              {names.map((name, j) => (
                <g key={j} fill={color(j)}>
                  {form === "line" && (
                    <polyline
                      fill="none"
                      stroke={color(j)}
                      strokeWidth={2}
                      points={data.map((d, i) => center(i) + "," + y(d.values[j])).join(" ")}
                    />
                  )}
                  {data.map(({ label, values }, i) => {
                    const v = values[j];
                    const tip = (
                      <title>
                        {label} · {name}: {v}
                      </title>
                    );
                    const offset = i * step + step / 8 + j * thickness;
                    if (form === "line")
                      return (
                        <circle key={i} cx={center(i)} cy={y(v)} r={3}>
                          {tip}
                        </circle>
                      );
                    return (
                      <rect
                        key={i}
                        x={bars ? width * ratio(Math.min(0, v)) : offset}
                        y={bars ? offset : y(Math.max(0, v))}
                        width={bars ? (width * Math.abs(v)) / span : thickness}
                        height={bars ? thickness : (height * Math.abs(v)) / span}
                      >
                        {tip}
                      </rect>
                    );
                  })}
                </g>
              ))}
            </g>
          </svg>
        </>
      )}
      <table className={heat ? "w-full text-right" : "sr-only"}>
        <thead>
          <tr>
            {header.map((name, i) => (
              <th key={i} scope="col" className="p-1">
                {cell(name)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {data.map(({ label, values }, i) => (
            <tr key={i}>
              <th scope="row" className="p-1 text-left">
                {label}
              </th>
              {values.map((v, j) => (
                <td
                  key={j}
                  className="p-1"
                  style={
                    heat
                      ? { background: "color-mix(in srgb, " + color(0) + " " + ratio(v) * 55 + "%, transparent)" }
                      : undefined
                  }
                >
                  {v}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </figure>
  );
}
