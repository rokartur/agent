// Which inline code names a file, by its shape alone. The rules and the names follow T3 Code,
// packages/shared/src/markdownLinks.ts (`inlineCodeFilePathCandidate`, MIT, public/licenses/t3-code-MIT.txt).

const POSITION = /(?::\d+(?::\d+|[-–]\d+)?|#L\d+(?:C\d+)?(?:[-–]L?\d+(?:C\d+)?)?)$/i;
const FROM_HERE = /^(?:~|\.{1,2})\//;
/** `/review` is a command and `/api/users` a route: an absolute path starts at a folder a disk has. */
const FROM_ROOT =
  /^\/(?:Applications|Users|Volumes|bin|boot|dev|etc|home|lib|lib64|media|mnt|opt|private|proc|root|run|sbin|srv|sys|tmp|usr|var|workspaces?)\//;
const DRIVE = /^[a-z]:[\\/]/i;
const PLAIN_NAME = /^[\p{L}\p{M}\p{N}._$+@()[\]-]+$/u;
/** `claude-3.5-sonnet` ends in a version, not in an extension. */
const VERSION = /\d\.\d[^.]*$/;
const EXTENSION = /\.[\p{L}\p{N}_-]+$/u;
const FILES_WITHOUT_EXTENSION = new Set(
  "Makefile makefile GNUmakefile Dockerfile Containerfile Justfile justfile Rakefile Gemfile Procfile Brewfile Caddyfile Vagrantfile Jenkinsfile Podfile Fastfile Appfile Pipfile Tiltfile Earthfile Snakefile Dangerfile Guardfile Capfile Cartfile Berksfile BUILD WORKSPACE LICENSE LICENCE COPYING NOTICE AUTHORS CONTRIBUTORS CHANGELOG README CODEOWNERS".split(
    " ",
  ),
);
const TLDS = new Set(
  "com net org io dev app ai co edu gov mil info biz xyz me tv gg chat cloud site online tech store link".split(" "),
);
/** With a line after it, `lib.rs:12` or `allocator.cc:217` is a file all the same. */
const COUNTRY_TLDS = new Set(
  "uk de fr nl se no fi dk pl ch at be es it pt eu us ca au nz jp kr cn br ru mx ie cz tr sg hk cc".split(" "),
);

/** The link to the file inline code names, or null for any other code. Code with a space stays code: it may as well be
 * a command. */
export function codePath(code: string): string | null {
  const text = code.trim();
  if (/[\s`<>?*]|:\/\/|\.\.\.|…|^\$[A-Z_]/.test(text)) return null;
  const path = DRIVE.test(text) ? text : text.replaceAll("\\", "/");
  const position = POSITION.exec(path)?.[0] ?? "";
  const file = path.slice(0, path.length - position.length);
  if (file.includes("#")) return null;
  const rooted = FROM_HERE.test(file) || FROM_ROOT.test(file) || DRIVE.test(file);
  if (!rooted && !isRelativeFile(file, position !== "")) return null;
  const range = /^:(\d+)[-–](\d+)$/.exec(position);
  return file + (range ? `#L${range[1]}-L${range[2]}` : position);
}

function isRelativeFile(file: string, hasPosition: boolean) {
  const parts = file.split("/");
  // `config.json` alone may be any word of the code; with a line it names a file.
  if (parts.length === 1 && !hasPosition) return false;
  if (!parts.every((part) => PLAIN_NAME.test(part)) || isHost(parts[0], hasPosition)) return false;
  const name = parts.at(-1)!;
  return FILES_WITHOUT_EXTENSION.has(name) || (EXTENSION.test(name) && !VERSION.test(name));
}

function isHost(part: string, hasPosition: boolean) {
  const labels = part.toLowerCase().split(".");
  const last = labels.at(-1)!;
  if (part === "localhost" || /^\d+(?:\.\d+)+$/.test(part)) return true;
  if (labels.length < 2 || labels[0] === "") return false;
  return TLDS.has(last) || (!hasPosition && COUNTRY_TLDS.has(last));
}
