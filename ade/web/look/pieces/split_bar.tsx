import { useState } from "react";
import { ShareBar, tokenSegments } from "../../src/usage-dialogs";

const tokens = { uncached_input: 1_240_000, cached_input: 5_830_000, cache_creation: 412_000, output: 96_000 };
const money = [
  { id: "claude", label: "Claude Code", value: 41.27, color: "var(--series-1)" },
  { id: "codex", label: "Codex", value: 12.5, color: "var(--series-2)" },
  { id: "gemini", label: "Gemini", value: 0.31, color: "var(--series-3)" },
];

export default () => {
  const [segments] = useState(() => tokenSegments(tokens as never));
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 32, padding: 24 }}>
      <ShareBar title="Tokens by type" segments={segments} />
      <ShareBar title="Share of priced spending" money segments={money} />
    </div>
  );
};
