// The browser tab's IPC types against the ones bindings.ts generates from browser.rs and local_page.rs, checked by
// `bun run typecheck`: a field Rust renames, adds or drops fails here. The tab's numbers are finite where JSON may carry
// Rust's f64 as null, and a cancelled pick's `cancelled` is always true.
import { describe, expectTypeOf, test } from "vitest";
import type * as Rust from "./bindings.ts";
import type { Address } from "./browser-address.ts";
import type * as Web from "./browser-ipc.ts";
import type { McpAppCsp } from "./mcp-app.ts";

describe("the browser's IPC types are the Rust types", () => {
  test("what the tab sends, Rust takes", () => {
    expectTypeOf<Address>().toEqualTypeOf<Rust.BrowserAddress>();
    expectTypeOf<Web.BrowserBounds>().toExtend<Rust.BrowserBounds>();
    expectTypeOf<Web.BrowserOpening>().toExtend<Rust.BrowserOpening>();
    expectTypeOf<keyof Web.BrowserOpening>().toEqualTypeOf<keyof Rust.BrowserOpening>();
    expectTypeOf<Web.BrowserAction>().toExtend<Rust.BrowserAction>();
    expectTypeOf<McpAppCsp>().toEqualTypeOf<Rust.McpAppCsp_Deserialize>();
  });

  test("what Rust sends, the tab reads by the same names", () => {
    expectTypeOf<Web.BrowserAppearance>().toEqualTypeOf<Rust.BrowserAppearance>();
    expectTypeOf<Web.BrowserProblem>().toEqualTypeOf<Rust.BrowserProblem>();
    expectTypeOf<Web.BrowserKey>().toEqualTypeOf<Rust.BrowserKey>();
    expectTypeOf<Web.BrowserKeyEvent>().toEqualTypeOf<Rust.BrowserKeyEvent>();
    expectTypeOf<Web.FindResult>().toEqualTypeOf<Rust.FindResult>();
    expectTypeOf<Web.BrowserCapture>().toEqualTypeOf<Rust.BrowserCapture>();
    expectTypeOf<Web.LocalServer>().toEqualTypeOf<Rust.LocalServer_Serialize>();
    expectTypeOf<Web.RecentPage>().toEqualTypeOf<Rust.RecentPage_Serialize>();
    expectTypeOf<Web.McpAppDocument>().toEqualTypeOf<Rust.McpAppDocument>();
    expectTypeOf<keyof Web.BrowserState>().toEqualTypeOf<keyof Rust.BrowserState_Serialize>();
    expectTypeOf<Web.BrowserState>().toExtend<Rust.BrowserState_Serialize>();
    expectTypeOf<keyof Web.PickedElement>().toEqualTypeOf<keyof Rust.PickedElement_Serialize>();
    expectTypeOf<keyof Web.PickedBox>().toEqualTypeOf<keyof Rust.PickedBox_Serialize>();
    expectTypeOf<Web.BrowserPick>().toExtend<Rust.BrowserPick_Serialize>();
  });
});
