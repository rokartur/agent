import { Button } from "@rokartur/ui/button";
import { openMemory } from "../../src/memory-document";
import { MemoryEditor } from "../../src/memory-editor";

const content = "# Memory\n\n- Tests run with `cargo test`.\n- Commits are small.\n";

export default () => (
  <div style={{ padding: 24 }}>
    <Button onClick={() => openMemory("s1", { ticket: 1, title: null, path: "~/work/app/.agents/memory/MEMORY.md", content })}>Memory</Button>
    <MemoryEditor />
  </div>
);
