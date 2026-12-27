import { SegmentedControlList, SegmentedControlRoot } from "@rokartur/ui/segmented-control";
import { useState } from "react";

const options = (labels: string[]) => labels.map((label) => ({ value: label, label }));

const Control = ({ labels, first = 0, className }: { labels: string[]; first?: number; className?: string }) => {
  const [value, setValue] = useState(labels[first]!);
  return (
    <SegmentedControlRoot label={labels[0]} options={options(labels)} value={value} onValueChange={setValue} className={className}>
      <SegmentedControlList />
    </SegmentedControlRoot>
  );
};

// It keeps the chosen option in sight by its place in the nearest positioned element, so without one near it goes too far.
const narrow = { position: "relative", display: "flex", width: 220 } as const;

export default () => (
  <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 16, padding: 24 }}>
    <Control labels={["System", "Light", "Dark"]} first={1} />
    <Control labels={["Inbox (3)", "Active work"]} className="[--text-muted:var(--text-secondary)]" />
    <div style={narrow}><Control labels={["Chats", "Work", "Memory", "Computer", "Settings"]} first={2} /></div>
    <div style={narrow}><Control labels={["Chats", "Work", "Memory", "Computer", "Settings"]} /></div>
  </div>
);
