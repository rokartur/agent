import { execFileSync } from "node:child_process";
import { existsSync } from "node:fs";
import { dirname, join } from "node:path";
import { licenseFiles, webPage } from "./npm-licenses.ts";

/** A Rust crate the app is built from. `texts`: its license files, as places in the manifest's list of them. */
export type CrateNotice = { name: string; version: string; license: string; source?: string; texts: number[] };

type Metadata = {
  workspace_members: string[];
  packages: {
    id: string;
    name: string;
    version: string;
    license: string | null;
    license_file: string | null;
    repository: string | null;
    /** Null for a crate of this repository. */
    source: string | null;
    manifest_path: string;
    targets: { kind: string[] }[];
  }[];
  resolve: { nodes: { id: string; deps: { pkg: string; dep_kinds: { kind: string | null }[] }[] }[] };
};

/** The crates in the app on this system, and their license files, each text once. Reads only what cargo has on disk. */
export function crateNotices(ade: string): { crates: CrateNotice[]; texts: string[] } {
  const metadata = readMetadata(ade);
  const texts = new Map<string, number>();
  const placeOf = (text: string) => {
    if (!texts.has(text)) texts.set(text, texts.size);
    return texts.get(text)!;
  };
  const crates = (metadata ? shippedCrates(metadata) : []).map((each) => {
    const dir = dirname(each.manifest_path);
    const named = each.license_file && join(dir, each.license_file);
    return {
      name: each.name,
      version: each.version,
      license: each.license ?? "",
      source: webPage(each.repository ?? undefined),
      texts: [...new Set(licenseFiles(dir, named && existsSync(named) ? [named] : []).map(placeOf))],
    };
  });
  return { crates: crates.toSorted((a, b) => a.name.localeCompare(b.name, "en")), texts: [...texts.keys()] };
}

function readMetadata(ade: string): Metadata | undefined {
  // rustup would download the pinned compiler where only the page is built.
  const options = {
    cwd: ade,
    encoding: "utf8",
    maxBuffer: 2 ** 28,
    env: { ...process.env, RUSTUP_AUTO_INSTALL: "0" },
  } as const;
  try {
    const target =
      process.env.CARGO_BUILD_TARGET ?? execFileSync("cargo", ["-vV"], options).match(/^host: (.+)$/m)![1]!;
    const asked = ["metadata", "--format-version", "1", "--locked", "--offline", "--filter-platform", target];
    return JSON.parse(execFileSync("cargo", asked, options)) as Metadata;
  } catch (error) {
    // scripts/package.sh refuses to package a page built this way.
    console.warn(`No Rust crates in the open source licenses, run cargo fetch --locked in ade first: ${String(error)}`);
    return undefined;
  }
}

/** What the workspace's crates need at run time: not for tests or build scripts, nor a macro, which runs in the compiler. */
export function shippedCrates({ workspace_members, packages, resolve }: Metadata) {
  const byId = new Map(packages.map((each) => [each.id, each]));
  const nodes = new Map(resolve.nodes.map((node) => [node.id, node]));
  const found = new Set<string>();
  const visit = (id: string) => {
    if (found.has(id) || byId.get(id)!.targets.some(({ kind }) => kind.includes("proc-macro"))) return;
    found.add(id);
    for (const { pkg, dep_kinds } of nodes.get(id)!.deps) if (dep_kinds.some(({ kind }) => kind === null)) visit(pkg);
  };
  workspace_members.forEach(visit);
  return [...found].map((id) => byId.get(id)!).filter(({ source }) => source !== null);
}
