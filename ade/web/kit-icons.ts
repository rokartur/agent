import { join } from "node:path";
import type { Plugin } from "vite";
import type { IconName } from "./icons.ts";

// The Tabler icons @rokartur/ui draws in this app, by the glyph that takes their place.
export const KIT = {
  IconAdjustmentsHorizontal: "settings-2",
  IconAlertCircle: "circle-alert",
  IconAlertTriangle: "triangle-alert",
  IconArrowBackUp: "undo-2",
  IconArrowNarrowDown: "arrow-down",
  IconArrowNarrowUp: "arrow-up",
  IconArrowUp: "arrow-up",
  IconArrowUpRight: "arrow-up-right",
  IconArrowsVertical: "move-vertical",
  IconBallVolleyball: "volleyball",
  IconBook: "book-open",
  IconBulb: "lightbulb",
  IconCheck: "check",
  IconChevronDown: "chevron-down",
  IconChevronLeft: "chevron-left",
  IconChevronRight: "chevron-right",
  IconChevronUp: "chevron-up",
  IconCircleCheck: "circle-check",
  IconCircleHalf2: "contrast",
  IconCircleX: "circle-x",
  IconClearAll: "brush-cleaning",
  IconClock: "clock",
  IconCode: "code-xml",
  IconCoffee: "coffee",
  IconCommand: "command",
  IconCopy: "copy",
  IconDatabaseFilled: "database",
  IconDots: "ellipsis",
  IconDownload: "download",
  IconFile: "file",
  IconFileArrowRight: "file-symlink",
  IconFileCodeFilled: "file-code",
  IconFileDiff: "diff",
  IconFileDiffFilled: "diff",
  IconFileMinus: "file-minus",
  IconFilePlus: "file-plus",
  IconFileText: "file-text",
  IconFlag: "flag",
  IconFolder: "folder",
  IconFolderOpen: "folder-open",
  IconGitCompare: "diff",
  IconHelpCircle: "circle-question-mark",
  IconInfoCircle: "info",
  IconLayoutColumns: "columns-2",
  IconLayoutRows: "rows-2",
  IconLink: "link",
  IconListTree: "list-tree",
  IconLoader2: "loader-circle",
  IconMapPin: "map-pin",
  IconMessageExclamation: "message-square-warning",
  IconMicrophone: "mic",
  IconMoodSmile: "smile",
  IconOctagon: "octagon-alert",
  IconPaperclip: "paperclip",
  IconPaw: "leaf",
  IconPencil: "pencil",
  IconPlaneTilt: "plane",
  IconPlayerStopFilled: "square",
  IconPlus: "plus",
  IconRefresh: "refresh-cw",
  IconSearch: "search",
  IconTextWrap: "wrap-text",
  IconTrash: "delete",
  IconTriangleSquareCircle: "triangle",
  IconWorld: "globe",
  IconX: "close",
} satisfies Record<string, IconName>;

/** Stands in for `@tabler/icons-react`, so @rokartur/ui draws the app's own icons. */
export function kitIcons(): Plugin {
  const id = "\0virtual:kit-icons";
  return {
    name: "ade-kit-icons",
    enforce: "pre",
    resolveId(source, importer) {
      if (source === "@tabler/icons-react" && importer !== id) return id;
    },
    load(resolved) {
      if (resolved === id) return code;
    },
  };
}

// An <svg> filled with the text color behind the glyph's mask: the kit sizes and spins its icons as `svg`. The names
// KIT lacks, which only the gallery shows, stay Tabler's.
const code = `
import { createElement } from "react";
import { icons } from ${JSON.stringify(join(import.meta.dirname, "icons.ts"))};
export * from "@tabler/icons-react";
const glyph = (name) => ({ size = 24, stroke, color = "currentColor", style, ...rest }) =>
  createElement("svg", { ...rest, width: size, height: size, style: { backgroundColor: color, maskImage: 'url("' + icons[name] + '")', maskSize: "100% 100%", ...style } });
${Object.entries(KIT)
  .map(([name, key]) => `export const ${name} = /* @__PURE__ */ glyph("${key}");`)
  .join("\n")}
`;
