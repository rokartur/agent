// The window's handoff types against the ones bindings.ts generates from the session server's, checked by
// `bun run typecheck`: a field Rust renames or drops fails here. What `sessionHandoff` answers, `SessionInfo.transfer`
// and `MoveDestination` must fit environment-handoff-model.ts, and its options must be what `sessionHandoff` takes.
import { describe, expectTypeOf, test } from "vitest";
import type * as Rust from "./bindings.ts";
import type {
  HandoffControl,
  HandoffDestination,
  HandoffOptions,
  HandoffReply,
  HandoffTransfer,
} from "./environment-handoff-model.ts";
import type { sessionHandoff } from "./ipc.ts";

describe("the handoff types are the session server's", () => {
  test("what the session server sends, the window reads by the same names", () => {
    expectTypeOf<Rust.SessionReply>().toExtend<HandoffReply>();
    expectTypeOf<Exclude<keyof HandoffReply, keyof Rust.SessionReply_Deserialize>>().toEqualTypeOf<never>();
    expectTypeOf<NonNullable<Rust.SessionInfo["transfer"]>>().toExtend<HandoffTransfer>();
    expectTypeOf<keyof HandoffTransfer>().toEqualTypeOf<keyof Rust.ThreadTransfer_Deserialize>();
    expectTypeOf<Rust.MoveDestination_Deserialize>().toExtend<HandoffDestination>();
    expectTypeOf<keyof HandoffDestination>().toEqualTypeOf<keyof Rust.MoveDestination_Deserialize>();
  });

  test("what the window sends, the session server takes", () => {
    expectTypeOf<HandoffOptions>().toExtend<Rust.HandoffOptions_Serialize>();
    expectTypeOf<keyof HandoffOptions>().toEqualTypeOf<keyof Rust.HandoffOptions_Deserialize>();
    // `control` is `sessionHandoff` with the session's id bound.
    expectTypeOf<
      (text: string, handoff?: HandoffOptions) => ReturnType<typeof sessionHandoff>
    >().toExtend<HandoffControl>();
  });
});
