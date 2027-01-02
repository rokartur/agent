import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join } from "node:path";
import type { Plugin } from "vite";
import { crateNotices, type CrateNotice } from "./crate-licenses.ts";

/** An npm package the interface is built from. `text` is empty when the package ships no license file. */
export type NpmNotice = { name: string; version: string; license: string; source?: string; text: string };
/** `versions`: of what the app ships apart from npm and crates, by its name in settings-licenses.tsx. */
export type NoticeManifest = {
  packages: NpmNotice[];
  crates: CrateNotice[];
  /** The license files of the crates. */
  texts: string[];
  versions: Record<string, string>;
};

const FILE = "licenses/packages.json";

/** Writes the licenses and versions of what the app is built from, for Settings → Open source licenses. */
export function npmLicenses(): Plugin {
  let root = "";
  return {
    name: "ade-npm-licenses",
    configResolved(config) {
      root = config.root;
    },
    generateBundle() {
      this.emitFile({ type: "asset", fileName: FILE, source: JSON.stringify(noticeManifest(root)) });
    },
    configureServer(server) {
      server.middlewares.use(`/${FILE}`, (_request, response) => {
        response.setHeader("Content-Type", "application/json");
        response.end(JSON.stringify(noticeManifest(root)));
      });
    },
  };
}

type Package = {
  version: string;
  license?: string;
  repository?: string | { url?: string };
  dependencies?: Record<string, string>;
};
const packageAt = (dir: string) => JSON.parse(readFileSync(join(dir, "package.json"), "utf8")) as Package;

export function noticeManifest(root: string): NoticeManifest {
  const found = new Map<string, NpmNotice>();
  const visit = (name: string, from: string) => {
    const dir = installed(name, from);
    if (found.has(dir)) return;
    const { version, license = "", repository, dependencies = {} } = packageAt(dir);
    found.set(dir, { name, version, license, source: webPage(repository), text: licenseText(dir) });
    for (const needed of Object.keys(dependencies)) visit(needed, dir);
  };
  for (const name of Object.keys(packageAt(root).dependencies ?? {})) visit(name, root);
  return {
    packages: [...found.values()].toSorted((a, b) => a.name.localeCompare(b.name, "en")),
    ...crateNotices(join(root, "..")),
    versions: shippedVersions(root),
  };
}

/** The package's folder as Node finds it: in the nearest node_modules at `from` or above. */
function installed(name: string, from: string): string {
  const dir = join(from, "node_modules", name);
  if (existsSync(join(dir, "package.json"))) return dir;
  if (dirname(from) === from) throw new Error(`The npm package ${name} is not installed`);
  return installed(name, dirname(from));
}

/** The project's page: npm writes a repository as git+https://host/it.git, or as owner/it for GitHub. */
export function webPage(repository: Package["repository"]): string | undefined {
  const url = typeof repository === "string" ? repository : repository?.url;
  const short = url?.match(/^(?:github:)?([\w.-]+\/[\w.-]+)$/);
  if (short) return `https://github.com/${short[1]}`;
  const page = url?.match(/^(?:git\+)?(?:https?|git):\/\/(.+?)(?:\.git)?$/);
  return page ? `https://${page[1]}` : undefined;
}

const licenseText = (dir: string) => licenseFiles(dir).join("\n\n");

/** The texts of the license files in `dir` and of `others`. */
export function licenseFiles(dir: string, others: string[] = []): string[] {
  const files = readdirSync(dir)
    .filter((file) => /^(licen[cs]e|copying|notice)/i.test(file))
    .map((file) => join(dir, file))
    .filter((file) => statSync(file).isFile());
  return [...new Set([...files.toSorted(), ...others])].map((file) => readFileSync(file, "utf8").trim());
}

/** The versions pinned where the app takes them from: the agent's tools in scripts/tools.sh, a crate in Cargo.toml. */
function shippedVersions(root: string): Record<string, string> {
  const tools = readFileSync(join(root, "../scripts/tools.sh"), "utf8");
  const host = readFileSync(join(root, "../host/Cargo.toml"), "utf8");
  const pins = {
    ripgrep: tools.match(/\/ripgrep\/releases\/download\/([\d.]+)\//),
    fd: tools.match(/\/fd\/releases\/download\/v([\d.]+)\//),
    jq: tools.match(/\/jq-([\d.]+)\//),
    "transcribe.cpp": host.match(/^transcribe-cpp = "=([\d.]+)"/m),
  };
  const versions: Record<string, string> = {
    "lucide-static": packageAt(installed("lucide-static", root)).version,
  };
  for (const [name, pin] of Object.entries(pins)) {
    if (!pin) throw new Error(`No version of ${name} where npm-licenses.ts reads it`);
    versions[name] = pin[1]!;
  }
  return versions;
}
