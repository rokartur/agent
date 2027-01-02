// What a file is drawn as, by its name. The names, extensions and colors are T3 Code's (packages/shared/src/
// fileTreeIcons.ts and apps/web/src/components/chat/PierreEntryIcon.tsx, MIT, public/licenses/t3-code-MIT.txt) and those
// of the @pierre/trees set it extends.
import type { IconName } from "../icons";

/** `label` is drawn as letters, on a plate when it is a logo that T3 draws on one. */
export type FileMark = { icon: IconName; color: string } | { label: string; plate: boolean; color: string };

const BLUE = "light-dark(#1a85d4, #69b1ff)";
const GREEN = "light-dark(#199f43, #5ecc71)";
const ORANGE = "light-dark(#d47628, #ffa359)";
const RED = "light-dark(#d52c36, #ff6762)";
const VIOLET = "light-dark(#693acf, #9d6afb)";
const PURPLE = "light-dark(#a631be, #d568ea)";
const PINK = "light-dark(#d32a61, #ff678d)";
const CYAN = "light-dark(#1ca1c7, #68cdf2)";
const YELLOW = "light-dark(#d5a910, #ffd452)";
const GRAY = "light-dark(#84848a, #adadb1)";

const icon = (icon: IconName, color: string): FileMark => ({ icon, color });
const plate = (label: string, color: string): FileMark => ({ label, plate: true, color });
const letters = (label: string, color: string): FileMark => ({ label, plate: false, color });

const TYPESCRIPT = plate("TS", BLUE);
const JAVASCRIPT = plate("JS", YELLOW);
const MARKDOWN = letters("M↓", GREEN);
const SHELL = plate("$_", GREEN);
const RUBY = plate("RB", RED);
const DOCKER = icon("brand-docker", BLUE);
const GIT = icon("brand-git", "light-dark(#d5512f, #ff8c5b)");
const C = plate("C", BLUE);
const NEXT = icon("brand-nextjs", GRAY);
const TAILWIND = icon("brand-tailwind", CYAN);
const VITE = icon("zap", PURPLE);

const NAMES = table([
  [".gitattributes .gitignore .gitkeep .gitmodules", GIT],
  ["package.json", icon("brand-npm", RED)],
  ["tsconfig.json", TYPESCRIPT],
  ["dockerfile .dockerignore compose.yaml compose.yml docker-compose.yaml docker-compose.yml", DOCKER],
  ["docker-compose.override.yml", DOCKER],
  [".bash_profile .bashrc .zprofile .zshenv .zshrc", SHELL],
  ["gemfile rakefile", RUBY],
  ["agents.md", icon("square-terminal", GRAY)],
  ["next.config.js next.config.mjs next.config.mts next.config.ts", NEXT],
  ["tailwind.config.cjs tailwind.config.js tailwind.config.mjs tailwind.config.ts", TAILWIND],
  ["vite.config.js vite.config.mjs vite.config.mts vite.config.ts", VITE],
  ["bootstrap.css bootstrap.min.css bootstrap.js bootstrap.min.js", icon("brand-bootstrap", VIOLET)],
  [".terraform.lock.hcl", plate("TF", VIOLET)],
]);

const EXTENSIONS = table([
  ["ts tsx cts mts", TYPESCRIPT],
  ["js jsx cjs mjs", JAVASCRIPT],
  ["test.ts spec.ts test.tsx spec.tsx", plate("TS", RED)],
  ["test.js spec.js test.jsx spec.jsx", plate("JS", RED)],
  ["md mdx markdown", MARKDOWN],
  ["html htm xhtml", plate("#", ORANGE)],
  ["css scss sass less styl postcss", plate("CSS", VIOLET)],
  ["json jsonc json5 jsonl", letters("{}", ORANGE)],
  ["yml yaml", icon("workflow", RED)],
  ["toml", letters("[T]", GRAY)],
  ["sh bash zsh fish csh ksh", SHELL],
  ["ps1 psm1 psd1", plate(">_", BLUE)],
  ["py pyi pyw pyx", icon("brand-python", BLUE)],
  ["rb erb gemspec rake", RUBY],
  ["rs", plate("RS", ORANGE)],
  ["go", letters("GO", CYAN)],
  ["c h cc cpp cxx hh hpp hxx inl", C],
  ["m mm", plate("C", "light-dark(#d5512f, #ff8c5b)")],
  ["cs csx", plate("C#", PURPLE)],
  ["swift", plate("SW", ORANGE)],
  ["java", plate("JV", ORANGE)],
  ["kt kts", icon("brand-kotlin", PINK)],
  ["php", icon("brand-php", VIOLET)],
  ["vue", icon("brand-vue", GREEN)],
  ["svelte", plate("SV", RED)],
  ["astro", plate("A", PURPLE)],
  ["dart", plate("DT", CYAN)],
  ["ex exs", plate("EX", PURPLE)],
  ["hs lhs", plate("HS", VIOLET)],
  ["lua luau", plate("LU", BLUE)],
  ["r", plate("R", BLUE)],
  ["scala", plate("SC", RED)],
  ["zig", plate("Z", ORANGE)],
  ["wasm wast wat", plate("WA", VIOLET)],
  ["tf tfstate tfvars", plate("TF", VIOLET)],
  ["gql graphql", plate("GQ", PINK)],
  ["sql db sqlite sqlite3", icon("database", PURPLE)],
  ["png jpg jpeg gif webp avif bmp ico icns tif tiff heic heif", icon("image", PINK)],
  ["mp4 m4v webm mov ogv avi mkv", icon("film", "#a631be")],
  ["ttf otf eot woff woff2", letters("Aa", GRAY)],
  ["zip 7z bz2 gz jar rar tar tgz war xz", icon("file-archive", ORANGE)],
  ["code-workspace", icon("brand-vscode", BLUE)],
  ["pdf", icon("file-type", RED)],
  ["doc docx odt rtf", icon("file-text", BLUE)],
  ["xls xlsx ods csv tsv", icon("file-spreadsheet", GREEN)],
  ["ppt pptx odp", icon("presentation", ORANGE)],
  ["epub", icon("book-open", VIOLET)],
  ["xml xsd xsl xslt", icon("code-xml", ORANGE)],
  ["diff patch", icon("diff", GREEN)],
]);

/** The mark of a file by its whole name, then by its longest known extension; undefined for a file of no known type. */
export function fileMark(name: string): FileMark | undefined {
  const parts = name.toLowerCase().split(".");
  const known = NAMES.get(parts.join("."));
  if (known) return known;
  for (let at = 1; at < parts.length; at++) {
    const mark = EXTENSIONS.get(parts.slice(at).join("."));
    if (mark) return mark;
  }
}

function table(rows: [names: string, mark: FileMark][]) {
  return new Map(rows.flatMap(([names, mark]) => names.split(" ").map((name) => [name, mark] as const)));
}
