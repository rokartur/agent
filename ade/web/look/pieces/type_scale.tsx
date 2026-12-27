const words = "The quick brown fox, primary 0123";
const sizes = [[11, 14], [12, 16], [12, 18], [13, 20], [14, 20], [14, 22.75], [16, 24], [18, 28], [30, 36]] as const;
const column = { display: "flex", flexDirection: "column", alignItems: "flex-start" } as const;

const Sizes = ({ weight }: { weight: number }) =>
  sizes.map(([size, line], index) => (
    <div key={index} style={{ whiteSpace: "nowrap", fontWeight: weight, fontSize: size, lineHeight: `${line}px` }}>{words}</div>
  ));

export default () => (
  <div style={{ display: "flex", padding: 16, gap: 16 }}>
    {[400, 500, 600].map((weight) => <div key={weight} style={column}><Sizes weight={weight} /></div>)}
    <div style={{ ...column, fontFamily: "var(--font-mono)" }}><Sizes weight={400} /></div>
    <div style={{ ...column, fontFamily: "var(--font-sans)" }}><Sizes weight={500} /></div>
  </div>
);
