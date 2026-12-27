import { TranscriptMarkdown } from "../../src/transcript-markdown";
import text from "./markdown_blocks.md?raw";

// The formulas come from a module of their own; it is here before the picture.
await import("../../src/transcript-katex");

export default () => (
  <div className="transcript-markdown" style={{ width: 592, padding: 24 }}>
    <TranscriptMarkdown text={text} options={{ wordWrap: true, math: true }} />
  </div>
);
