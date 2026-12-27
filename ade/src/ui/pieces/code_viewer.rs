use gpui_kit::prelude::*;
use gpui_kit::{AnyElement, App, Window, div, px};

use crate::ui::kit::code_viewer::CodeViewer;

const CODE: &str = r#"import { useState } from "react";

// A line that is longer than its place and so goes on under the edge, or wraps where that is asked for.
export function Counter({ from = 0 }: { from?: number }) {
	const [count, setCount] = useState(from);
	return <button onClick={() => setCount(count + 1)}>{count}</button>;
}"#;
const PATCH: &str = r#"@@ -1,4 +1,5 @@ export function Counter
 import { useState } from "react";
-const step = 1;
+const step = 2;
+const most = 10;
 
 export default Counter;"#;

pub fn page(_: &mut Window, _: &mut App) -> AnyElement {
    let long = (0..40).map(|line| format!("let line_{} = {};", line + 1, line * 7)).collect::<Vec<_>>().join("\n");
    let column = div().flex().flex_col().gap(px(16.)).w(px(560.)).p(px(24.));
    column
        .child(CodeViewer::fence("plain", "tsx", "", CODE, false))
        .child(CodeViewer::fence("numbered", "tsx", "title=counter.tsx startLine=9 {12,13}", CODE, false).wrap(true))
        .child(CodeViewer::fence("patch", "diff", "title=counter.tsx", PATCH, false))
        .child(CodeViewer::fence("long", "rust", "showLineNumbers", long, false))
        .into_any_element()
}
