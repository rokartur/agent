import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import type { Plugin } from "vite";

// Iconly Pro's license forbids redistributing its files: they come from the private submodule ade/assets/iconly at build
// time and land only in the built app. Without the submodule the build draws Lucide's icon of the same name.
const iconly = join(import.meta.dirname, "../assets/iconly");
const lucide = join(import.meta.dirname, "node_modules/lucide-static/icons");

const MIRRORED = "matrix(-1 0 0 1 24 0)";
const TURNED_LEFT = "rotate(-90 12 12)";
const TURNED_RIGHT = "rotate(90 12 12)";

// The Lucide name, the Iconly file and the transform that turns an Iconly icon into its mirrored or turned twin; the
// same table as ade/src/ui/icons.rs.
export const ICONLY = {
  "a-large-small": ["Light/Editor/Type.svg"],
  "archive-restore": ["Light/Arrow Actions/Unarchive.svg"],
  archive: ["Light/Arrow Actions/Archive.svg"],
  "arrow-down": ["Light/Arrow/Arrow Down MD.svg"],
  "arrow-left": ["Light/Arrow/Arrow left MD.svg"],
  "arrow-right": ["Light/Arrow/Arrow right MD.svg"],
  "arrow-up": ["Light/Arrow/Arrow Up MD.svg"],
  asterisk: ["Light/Math/Star 1.svg"],
  ban: ["Light/Symbols/Forbidden sign.svg"],
  "battery-charging": ["Light/Mobile/Charge battery.svg"],
  "battery-full": ["Light/Mobile/Full battery.svg"],
  "battery-low": ["Light/Mobile/Low battery.svg"],
  "battery-medium": ["Light/Mobile/Medium battery.svg"],
  "battery-warning": ["Light/Mobile/Battery warning.svg"],
  battery: ["Light/Devices/Battery.svg"],
  bell: ["Light/Essential/Notification.svg"],
  "book-open": ["Light/School & Learning/Book.svg"],
  bookmark: ["Light/Essential/Bookmark.svg"],
  bot: ["Light/Development/Bot.svg"],
  "building-2": ["Light/Building/Building.svg"],
  calendar: ["Light/Essential/Calendar.svg"],
  camera: ["Light/Essential/Camera.svg"],
  "case-sensitive": ["Light/Editor/Title case.svg"],
  "chart-pie": ["Light/Chart & Analytics/pie chart.svg"],
  check: ["Light/Alert/Checkmark.svg"],
  "chevron-down": ["Light/Arrow/Chevron Down.svg"],
  "chevron-left": ["Light/Arrow/Chevron Left.svg"],
  "chevron-right": ["Light/Arrow/Chevron Right.svg"],
  "chevron-up": ["Light/Arrow/Chevron Up.svg"],
  "chevrons-up-down": ["Light/Arrow/chevron expand verical.svg"],
  "circle-alert": ["Light/Essential/Danger.svg"],
  "circle-check": ["Light/Alert/Check circle.svg"],
  "circle-user": ["Light/User/user circle.svg"],
  "circle-x": ["Light/Alert/remove circle.svg"],
  "clipboard-paste": ["Light/Documentation/Clipboard.svg"],
  clock: ["Light/Essential/Time Circle.svg"],
  close: ["Light/Alert/Close remove.svg"],
  copy: ["Light/Documentation/Copy 1.svg"],
  cpu: ["Light/Computer & TV/cpu processor.svg"],
  dash: ["Light/Math/Minus 4.svg"],
  delete: ["Light/Essential/Delete.svg"],
  "ellipsis-vertical": ["Light/Essential/More Circle.svg", TURNED_RIGHT],
  ellipsis: ["Light/Essential/More Circle.svg"],
  "external-link": ["Light/Arrow Actions/External link.svg"],
  "eye-off": ["Light/Essential/Hide.svg"],
  eye: ["Light/Security/Eye.svg"],
  "file-text": ["Light/Essential/Document.svg"],
  file: ["Light/Essential/Paper.svg"],
  "folder-closed": ["Light/Essential/Folder.svg"],
  "folder-open": ["Light/Files/Folder File Open.svg"],
  "folder-plus": ["Light/Files/Folder File Add Plus.svg"],
  folder: ["Light/Essential/Folder.svg"],
  frame: ["Light/Cryptocurrency/Frame.svg"],
  funnel: ["Light/Essential/Filter.svg"],
  "gallery-vertical-end": ["Light/Grids & Layout/Gallery view.svg"],
  "git-branch": ["Light/Development/Git branch.svg"],
  "git-commit-horizontal": ["Light/Development/Commit git.svg"],
  "git-merge": ["Light/Development/Git merge.svg"],
  "git-pull-request": ["Light/Development/Git Pull request.svg"],
  github: ["Light/Brands/Github.svg"],
  globe: ["Light/Location/Globe.svg"],
  "hard-drive": ["Light/Server/Server.svg"],
  "heart-off": ["Light/Health/Heart close.svg"],
  heart: ["Light/Essential/Heart.svg"],
  inbox: ["Light/Message/Inbox.svg"],
  info: ["Light/Alert/info circle.svg"],
  inspector: ["Light/Search/Search scan 1.svg"],
  layers: ["Light/Design/Layers.svg"],
  "layout-dashboard": ["Light/Essential/Category.svg"],
  "loader-circle": ["Light/Loading/Loading circle-1.svg"],
  loader: ["Light/Development/Loading.svg"],
  map: ["Light/Location/Map.svg"],
  maximize: ["Light/Arrow/arrows diagonal maximize.svg"],
  "memory-stick": ["Light/Computer & TV/cpu processor 2.svg"],
  menu: ["Light/Editor/Hamburger menu.svg"],
  "message-circle": ["Light/Essential/Chat.svg"],
  mic: ["Light/Audio/Microphone.svg"],
  minimize: ["Light/Arrow/Shrink.svg"],
  minus: ["Light/Math/Minus 4.svg"],
  "mode-accept-edits": ["Light/AI/Magic wand.svg"],
  "mode-auto": ["Light/Essential/Shield Done.svg"],
  "mode-full-access": ["Light/Security/Lock open.svg"],
  "mode-plan": ["Light/Documentation/Clipboard tasks.svg"],
  "mode-supervised": ["Light/Hand Gesture/Palm.svg"],
  moon: ["Light/Weather/Moon.svg"],
  network: ["Light/Web/Network.svg"],
  palette: ["Light/Design/Color palette.svg"],
  "panel-bottom-open": ["Light/Arrow Actions/Menu open right.svg", TURNED_LEFT],
  "panel-bottom": ["Light/Arrow Actions/Menu close left 56002.svg", TURNED_LEFT],
  "panel-left-close": ["Light/Arrow Actions/Menu close left 56000.svg"],
  "panel-left-open": ["Light/Arrow Actions/Menu open right.svg"],
  "panel-left": ["Light/Arrow Actions/Menu close left 56002.svg"],
  "panel-right-close": ["Light/Arrow Actions/Menu close left 56000.svg", MIRRORED],
  "panel-right-open": ["Light/Arrow Actions/Menu open right.svg", MIRRORED],
  "panel-right": ["Light/Arrow Actions/Menu close left 56002.svg", MIRRORED],
  paperclip: ["Light/Documentation/Attach.svg"],
  pencil: ["Light/Essential/Edit.svg"],
  pause: ["Light/Audio/Pause.svg"],
  pin: ["Light/Location/Pin.svg"],
  play: ["Light/Essential/Play.svg"],
  plus: ["Light/Math/Plus 4.svg"],
  "redo-2": ["Light/Arrow/redo.svg"],
  redo: ["Light/Arrow/redo.svg"],
  "refresh-cw": ["Light/Arrow/Refresh.svg"],
  replace: ["Light/Essential/Swap.svg"],
  "resize-corner": ["Light/Photo/Resize.svg"],
  "rotate-cw": ["Light/Arrow/Right Rotation.svg"],
  scan: ["Light/Essential/Scan.svg"],
  search: ["Light/Essential/Search.svg"],
  send: ["Light/Essential/Send.svg"],
  "settings-2": ["Light/Essential/Filter.svg"],
  settings: ["Light/Essential/Setting.svg"],
  "sort-ascending": ["Light/Editor/Sort up.svg"],
  "sort-descending": ["Light/Editor/Sort down.svg"],
  "square-terminal": ["Light/Development/Terminal.svg"],
  square: ["Light/Shape/Square.svg"],
  "star-fill": ["Bold/Essential/Star.svg"],
  "star-off": ["Light/Essential/Star.svg"],
  star: ["Light/Essential/Star.svg"],
  sun: ["Light/Weather/Sun.svg"],
  "thumbs-down": ["Light/Hand Gesture/thumb dislike.svg"],
  "thumbs-up": ["Light/Hand Gesture/thumb like.svg"],
  "triangle-alert": ["Light/Essential/Danger 2.svg"],
  "undo-2": ["Light/Arrow/undo.svg"],
  undo: ["Light/Arrow/undo.svg"],
  user: ["Light/User/user.svg"],
  users: ["Light/User/users.svg"],
  "volume-2": ["Light/Essential/Volume Up.svg"],
  "wand-sparkles": ["Light/AI/Magic wand.svg"],
  "window-close": ["Light/Alert/Close remove.svg"],
  "window-maximize": ["Light/Shape/Square.svg"],
  "window-minimize": ["Light/Math/Minus 4.svg"],
  "window-restore": ["Light/Documentation/Copy 2.svg"],
  zap: ["Light/Photo/Flash.svg"],
  "zoom-in": ["Light/Search/zoom in.svg"],
  "zoom-out": ["Light/Search/zoom out.svg"],
} satisfies Record<string, [file: string, transform?: string]>;

export type IconName = keyof typeof ICONLY;

// Names Lucide lacks: the gpui kit's own icons and the composer's modes.
const LUCIDE_TWINS: Partial<Record<IconName, string>> = {
  close: "x",
  dash: "minus",
  github: "git-fork",
  inspector: "scan-search",
  "resize-corner": "move-diagonal-2",
  "sort-ascending": "arrow-up-narrow-wide",
  "sort-descending": "arrow-down-wide-narrow",
  "star-fill": "star",
  "window-close": "x",
  "window-maximize": "square",
  "window-minimize": "minus",
  "window-restore": "copy",
  "mode-accept-edits": "wand-sparkles",
  "mode-auto": "shield-check",
  "mode-full-access": "lock-open",
  "mode-plan": "clipboard-list",
  "mode-supervised": "hand",
};

/** `virtual:icons`: `iconSet` and `icons`, each name's SVG as a data URL. */
export function icons(): Plugin {
  const id = "virtual:icons";
  const set = existsSync(join(iconly, "Light")) ? "iconly" : "lucide";
  return {
    name: "ade-icons",
    resolveId: (source) => (source === id ? "\0" + id : undefined),
    load(resolved) {
      if (resolved !== "\0" + id) return;
      const urls: Record<string, string> = {};
      for (const [name, [file, transform]] of Object.entries(ICONLY) as [IconName, [string, string?]][]) {
        const svg =
          set === "iconly"
            ? transformed(readFileSync(join(iconly, file), "utf8"), transform)
            : readFileSync(join(lucide, `${LUCIDE_TWINS[name] ?? name}.svg`), "utf8");
        urls[name] = `data:image/svg+xml,${encodeURIComponent(svg)}`;
      }
      return `export const iconSet = ${JSON.stringify(set)};\nexport const icons = ${JSON.stringify(urls)};\n`;
    },
  };
}

function transformed(svg: string, transform?: string) {
  if (!transform) return svg;
  const open = svg.indexOf("<svg");
  const body = svg.indexOf(">", open) + 1;
  const close = svg.lastIndexOf("</svg>");
  return `${svg.slice(0, body)}<g transform="${transform}">${svg.slice(body, close)}</g>${svg.slice(close)}`;
}
