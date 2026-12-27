import {
  ComboboxChevron,
  ComboboxControl,
  ComboboxInput,
  ComboboxLabel,
  ComboboxList,
  ComboboxPopup,
  ComboboxRoot,
  ComboboxSearchIcon,
} from "@rokartur/ui/combobox";

const models = Array.from({ length: 14 }, (_, index) => ({
  value: `${index + 1}`,
  label: `Model ${index + 1}`,
  keywords: [`m${index + 1}`],
  disabled: index === 2,
}));

const One = ({ label, value, disabled }: { label: string; value?: string; disabled?: boolean }) => (
  <ComboboxRoot label={label} options={models} defaultValue={value} disabled={disabled} className="w-64">
    <ComboboxLabel className="sr-only" />
    <ComboboxControl>
      <ComboboxSearchIcon />
      <ComboboxInput placeholder="Search" />
      <ComboboxChevron />
    </ComboboxControl>
    <ComboboxPopup>
      <ComboboxList />
    </ComboboxPopup>
  </ComboboxRoot>
);

export default () => (
  <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 16, padding: 24 }}>
    <One label="Off" value="4" disabled />
    <One label="Empty" />
    <One label="Chosen" value="2" />
  </div>
);
