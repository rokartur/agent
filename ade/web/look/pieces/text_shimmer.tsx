import { TextShimmer } from "@rokartur/ui/text-shimmer";

const line = { fontSize: 13, lineHeight: "20px" };

// Both sides run with reduced motion, so this is the text at rest.
export default () => (
  <div style={{ display: "flex", flexDirection: "column", gap: 12, padding: 24 }}>
    <div style={line}><TextShimmer active>Running cargo nextest run --locked</TextShimmer></div>
    <div style={{ ...line, width: 140 }} className="truncate"><TextShimmer active>Running cargo nextest run --locked</TextShimmer></div>
    <div style={line} className="text-secondary"><TextShimmer active>Reading 14 files</TextShimmer></div>
  </div>
);
