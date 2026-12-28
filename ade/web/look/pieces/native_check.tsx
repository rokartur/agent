import { useState } from "react";

const row = { display: "flex", alignItems: "center", gap: 12 };
const none = () => undefined;
const some = (input: HTMLInputElement | null) => {
  if (input) input.indeterminate = true;
};

export default () => {
  const [on, setOn] = useState(false);
  return (
    <div style={{ display: "flex", flexDirection: "column", alignItems: "flex-start", gap: 12, padding: 24 }}>
      <div style={row}>
        <input type="checkbox" aria-label="Live" checked={on} onChange={(event) => setOn(event.target.checked)} />
        <input type="checkbox" aria-label="Off" checked={false} onChange={none} />
        <input type="checkbox" aria-label="On" checked onChange={none} />
        <input type="checkbox" aria-label="Some" checked={false} ref={some} onChange={none} />
        <input type="checkbox" aria-label="Off, disabled" checked={false} disabled onChange={none} />
        <input type="checkbox" aria-label="On, disabled" checked disabled onChange={none} />
        <input type="checkbox" aria-label="Some, disabled" checked={false} ref={some} disabled onChange={none} />
      </div>
      <label className="flex items-center gap-2 text-sm">
        <input type="checkbox" checked onChange={none} />
        Create a worktree
      </label>
      <label className="flex items-start gap-2 text-sm">
        <input type="checkbox" checked={false} onChange={none} />
        Use global servers
      </label>
      <div className="text-sm">
        <label>
          <input type="checkbox" checked={false} onChange={none} /> Keep empty lines
        </label>
      </div>
      <div style={row}>
        <input type="checkbox" aria-label="Staged" checked onChange={none} className="size-3.5 shrink-0 accent-current" />
        <input type="checkbox" aria-label="Unstaged" checked={false} onChange={none} className="size-3.5 shrink-0 accent-current" />
        <input type="checkbox" aria-label="Staged, disabled" checked disabled onChange={none} className="size-3.5 shrink-0 accent-current" />
        <input type="checkbox" aria-label="Unstaged, disabled" checked={false} disabled onChange={none} className="size-3.5 shrink-0 accent-current" />
      </div>
    </div>
  );
};
