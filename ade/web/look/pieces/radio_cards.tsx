import { RadioCardsRoot } from "@rokartur/ui/radio-cards";
import { useState } from "react";

const profiles = [
  { value: "personal", label: "Personal", description: "The profile of this window" },
  { value: "work", label: "Work" },
  { value: "locked", label: "Guest", description: "Signed out", disabled: true, disabledReason: "Close the browser that uses it first" },
  { value: "new", label: "A new profile with a name that is much too long to fit in one line of a card this wide", description: "It starts empty" },
];

export default () => {
  const [value, setValue] = useState("personal");
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 24, padding: 24, width: 440 }}>
      <RadioCardsRoot aria-label="Into" layout="list" options={profiles} value={value} onValueChange={setValue} />
    </div>
  );
};
