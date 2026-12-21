type Position = { line?: number; column?: number };
export type OutsideFile = { outside: string } & Position;
type Target = OutsideFile | ({ path: string } & Position);

const drive = /^[a-z]:\//i;
const scheme = /^[a-z][a-z0-9+.-]*:/i;

function segments(path: string) {
  const result: string[] = [];
  let escaped = false;
  for (const part of path.split("/")) {
    if (!part || part === ".") continue;
    if (part === "..") {
      if (!result.pop()) escaped = true;
    } else result.push(part);
  }
  return { result, escaped };
}

/** Split a link without probing any filesystem. Only a workspace-relative
 * target can be passed to IPC. An outside link authorizes nothing, and
 * carries just the basename needed for an explicit local file selection. */
export function fileLink(cwd: string, href: string, from = ""): Target | null {
  if (!href || href.length > 8192 || href.startsWith("#")) return null;
  let path = href.split(/[?#]/, 1)[0]!;
  const hash = /#L(\d+)(?:C(\d+))?(?:-L?\d+(?:C\d+)?)?$/i.exec(href);
  const suffix = hash ? null : /:(\d+)(?::(\d+))?$/.exec(path);
  // A line on "name.ext:12" is not a custom URL scheme. Plain schemes
  // such as "javascript:1" must still be rejected.
  if (suffix) {
    const name = path.slice(0, suffix.index);
    if (!name.includes(".") && !/[\\/]/.test(name)) return null;
    path = name;
  }
  const pos = hash ?? suffix;
  const line = pos ? Number(pos[1]) : undefined;
  const column = pos?.[2] ? Number(pos[2]) : undefined;
  if ([line, column].some((n) => n !== undefined && (!Number.isSafeInteger(n) || n < 1 || n > 0xffffffff))) return null;
  if (/^file:\/\//i.test(path)) {
    path = path.slice(7).replace(/^localhost\//i, "/");
    if (!path.startsWith("/")) return null;
    if (/^\/[a-z]:\//i.test(path)) path = path.slice(1);
  }
  try {
    path = decodeURIComponent(path).replaceAll("\\", "/");
  } catch {
    return null;
  }
  if (
    !path ||
    path.startsWith("//") ||
    path.endsWith("/") ||
    /\p{Cc}/u.test(path) ||
    (scheme.test(path) && !drive.test(path))
  )
    return null;
  const base = cwd.replaceAll("\\", "/");
  const rooted = path.startsWith("/") || drive.test(path);
  const windows = drive.test(base);
  const folder = segments(base).result;
  const { result: parts, escaped } = segments(rooted ? path : from.split("/").slice(0, -1).concat(path).join("/"));
  const name = parts.at(-1);
  if (!name || name.includes(":")) return null;
  const compare = (value: string) => (windows ? value.toLowerCase() : value);
  if (
    escaped ||
    path.startsWith("~/") ||
    (rooted &&
      (!base ||
        drive.test(path) !== windows ||
        !folder.every((s, i) => parts[i] !== undefined && compare(s) === compare(parts[i]!))))
  )
    return { outside: name, line, column };
  const relative = rooted ? parts.slice(folder.length) : parts;
  if (relative.length === 0 || relative.some((part) => part.includes(":"))) return null;
  return { path: relative.join("/"), line, column };
}
