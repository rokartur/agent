import { renameSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import type { Launch } from "./app";

// Both the op command in desktop mode and the bridge must be free of
// ambient service credentials. The bridge still needs the specific field.
export function withOnePassword(launch: Launch, output: "fixture" | "only-secret-fixture"): Launch {
  return (home, env, options) => {
    const node = join(home, "bin", "node");
    renameSync(node, node + ".original");
    const check = `#!/bin/sh
[ -z "$OP_SERVICE_ACCOUNT_TOKEN$OP_CONNECT_TOKEN$OP_CONNECT_HOST" ] || exit 4
`;
    writeFileSync(node, check + 'exec "$0.original" "$@"\n', { mode: 0o700 });
    writeFileSync(
      join(home, "bin", "op"),
      check +
        `[ "$#" = "4" ] && [ "$1" = read ] && [ "$4" = "op://Work/Agent/field" ] || exit 1
printf "${output}"
`,
      { mode: 0o700 },
    );
    return launch(
      home,
      {
        ...env,
        T3CODE_FEATURE_FLAGS: "secret_providers",
        OP_CONNECT_HOST: "https://fixture.invalid",
        OP_CONNECT_TOKEN: "test-connect",
        OP_SERVICE_ACCOUNT_TOKEN: "test-service",
      },
      options,
    );
  };
}
