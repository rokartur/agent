import { ScrollArea } from "@rokartur/ui/scroll-area";

const rows = Array.from({ length: 24 }, (_, index) => index);
const box = { width: 180, border: "1px solid var(--border)" };

export default () => (
  <div style={{ display: "flex", flexWrap: "wrap", gap: 24, padding: 24 }}>
    <div style={box}>
      <ScrollArea maxHeight={180} label="Down">
        {rows.map((row) => <div key={row} className="px-3 text-sm">Row {row + 1}</div>)}
      </ScrollArea>
    </div>
    <div style={box}>
      <ScrollArea maxHeight={180} orientation="both" label="Both ways">
        <div style={{ width: 400 }}>{rows.map((row) => <div key={row} className="px-3 text-sm whitespace-nowrap">Row {row + 1} goes on past the edge of the area to its end</div>)}</div>
      </ScrollArea>
    </div>
    <div style={box}>
      <ScrollArea orientation="horizontal" label="Across">
        <div style={{ width: 400 }} className="px-3 py-3 text-sm whitespace-nowrap">One line that goes on past the edge of the area to its end</div>
      </ScrollArea>
    </div>
    <div style={{ ...box, height: 120, overflow: "auto" }} data-testid="plain">
      {rows.map((row) => <div key={row} className="px-3 text-sm">Row {row + 1}</div>)}
    </div>
  </div>
);
