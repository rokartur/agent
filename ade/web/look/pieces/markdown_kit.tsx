import { Markdown } from "@rokartur/ui/markdown";
import text from "./markdown.md?raw";

export default () => (
  <div style={{ display: "flex", gap: 32, padding: 24 }}>
    <div style={{ width: 400 }}>
      <Markdown text={text} smooth={false} />
    </div>
    <div style={{ width: 640 }}>
      <Markdown text={text} smooth={false} size="base" anchors />
    </div>
  </div>
);
