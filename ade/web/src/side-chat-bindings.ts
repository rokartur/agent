// The types of `ade/tauri/src/branches.rs` as `bindings.ts` has them (`bindings_match_the_rust_types` in `ipc.rs`
// keeps that file true to the Rust types), under the names the feature's files use. What the page reads is the
// `_Serialize` form, with every field present; what it sends is the `_Deserialize` form, where an absent field is
// none.
export type {
  Branch,
  BranchKind,
  BranchOptions_Serialize as BranchOptions,
  BranchSetup,
  ForkArguments_Deserialize as ForkArguments,
  ForkPlan_Serialize as ForkPlan,
  Inherited,
  Mention,
  Related,
  Relations_Serialize as Relations,
} from "./bindings";
