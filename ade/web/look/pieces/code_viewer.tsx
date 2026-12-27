import { CodeBlock } from "@rokartur/ui/code-viewer";

const code = `import { useState } from "react";

// A line that is longer than its place and so goes on under the edge, or wraps where that is asked for.
export function Counter({ from = 0 }: { from?: number }) {
	const [count, setCount] = useState(from);
	return <button onClick={() => setCount(count + 1)}>{count}</button>;
}`;
const patch = `@@ -1,4 +1,5 @@ export function Counter
 import { useState } from "react";
-const step = 1;
+const step = 2;
+const most = 10;
 
 export default Counter;`;
const long = Array.from({ length: 40 }, (_, line) => `let line_${line + 1} = ${line * 7};`).join("\n");

export default () => (
  <div style={{ padding: 24, display: "grid", gridTemplateColumns: "minmax(0, 1fr)", gap: 16, width: 560 }}>
    <CodeBlock code={code} language="tsx" />
    <CodeBlock code={code} language="tsx" filename="counter.tsx" lineNumbers startLine={9} highlight={[12, 13]} defaultWrap />
    <CodeBlock code={patch} diff language="tsx" filename="counter.tsx" />
    <CodeBlock code={long} language="rust" lineNumbers />
  </div>
);
