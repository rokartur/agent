import { SearchField } from "@rokartur/ui/search-field";
import { useState } from "react";

export default () => {
  const [empty, setEmpty] = useState("");
  const [filled, setFilled] = useState("worktree");
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 16, padding: 24, width: 320 }}>
      <SearchField label="Sessions" hideLabel placeholder="Search sessions" value={empty} onValueChange={setEmpty} />
      <SearchField label="Filled" hideLabel placeholder="Search sessions" value={filled} onValueChange={setFilled} />
    </div>
  );
};
