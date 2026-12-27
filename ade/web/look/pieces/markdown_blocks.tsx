import { TranscriptMarkdown } from "../../src/transcript-markdown";
import text from "./markdown_blocks.md?raw";

export default () => (
  <div className="transcript-markdown" style={{ width: 592, padding: 24 }}>
    <TranscriptMarkdown text={text} options={{ wordWrap: true, math: true }} />
  </div>
);
