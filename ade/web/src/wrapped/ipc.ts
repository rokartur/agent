// The one read behind Wrapped. It reads local files in Rust, as Usage does, and nothing is sent from the computer.
import { invoke } from "@tauri-apps/api/core";
import type { WrappedHistory_Serialize as WrappedHistory } from "../bindings";
import type { ModelAliases, PriceOverrides } from "../usage-model";
import { COMPARED_FROM, WRAPPED_FROM, WRAPPED_UNTIL } from "./everyone";

/** When things happened in this computer's threads in the year, without a text, a title or a path. */
export const wrappedHistory = (aliases: ModelAliases, prices: PriceOverrides) =>
  invoke<WrappedHistory>("wrapped_history", {
    input: { since: WRAPPED_FROM, until: WRAPPED_UNTIL, compared_from: COMPARED_FROM, aliases, prices },
  });
