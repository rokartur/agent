import { expect, test } from "vitest";
import { shippedCrates } from "../crate-licenses";

const crate = (id: string, kind = "lib", source: string | null = "registry") => ({
  id,
  name: id,
  version: "1.0.0",
  license: "MIT",
  license_file: null,
  repository: null,
  source,
  manifest_path: `/${id}/Cargo.toml`,
  targets: [{ kind: [kind] }],
});
const needs = (pkg: string, ...kinds: (string | null)[]) => ({ pkg, dep_kinds: kinds.map((kind) => ({ kind })) });

test("the crates in the app are those its own crates need at run time, however deep", () => {
  const shipped = shippedCrates({
    workspace_members: ["ade"],
    packages: [
      crate("ade", "bin", null),
      crate("serde"),
      crate("itoa"),
      crate("serde_derive", "proc-macro"),
      crate("syn"),
      crate("cc"),
      crate("tempfile"),
      crate("never"),
    ],
    resolve: {
      nodes: [
        {
          id: "ade",
          deps: [needs("serde", "dev", null), needs("cc", "build"), needs("tempfile", "dev")],
        },
        { id: "serde", deps: [needs("itoa", null), needs("serde_derive", null)] },
        { id: "serde_derive", deps: [needs("syn", null)] },
        ...["itoa", "syn", "cc", "tempfile", "never"].map((id) => ({ id, deps: [] })),
      ],
    },
  });
  expect(shipped.map(({ name }) => name)).toEqual(["serde", "itoa"]);
});
