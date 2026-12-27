import { StreamingText } from "@rokartur/ui/streaming";

const text = "The words come in as they are written, and the last ones fade in.\n\nA caret stands after them while more is on its way.";

export default () => (
  <div style={{ padding: 24, display: "grid", gap: 24, width: 400 }}>
    <StreamingText text={text} smooth={false} />
    <StreamingText text={text} smooth={false} streaming />
  </div>
);
