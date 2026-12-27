import { SelectControl, SelectDescription, SelectLabel, SelectPopup, SelectRoot, SelectTrigger } from "@rokartur/ui/select";

const themes = [
  { value: "system", label: "System" },
  { value: "light", label: "Light" },
  { value: "dark", label: "Dark" },
  { value: "contrast", label: "High contrast", disabled: true },
];
const many = Array.from({ length: 24 }, (_, index) => ({ value: `${index}`, label: `Model ${index + 1}` }));

export default () => (
  <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 16, padding: 24 }}>
    <SelectRoot options={themes} defaultValue="light" label="Theme" description="Follows the system by default." style={{ width: 240 }}>
      <SelectLabel />
      <SelectControl><SelectTrigger /><SelectPopup /></SelectControl>
      <SelectDescription />
    </SelectRoot>
    <SelectRoot options={themes} defaultValue="system">
      <SelectControl><SelectTrigger className="w-auto gap-1 px-2" aria-label="Short" /><SelectPopup /></SelectControl>
    </SelectRoot>
    <SelectRoot options={many}>
      <SelectControl><SelectTrigger className="w-44" aria-label="Many" /><SelectPopup /></SelectControl>
    </SelectRoot>
    <SelectRoot options={themes} defaultValue="dark">
      <SelectControl disabled><SelectTrigger className="w-44" aria-label="Off" /><SelectPopup /></SelectControl>
    </SelectRoot>
    <SelectRoot options={themes} defaultValue="dark">
      <SelectControl><SelectTrigger className="min-h-6 border-0 bg-transparent px-1.5 text-xs" aria-label="Plain" /><SelectPopup /></SelectControl>
    </SelectRoot>
  </div>
);
