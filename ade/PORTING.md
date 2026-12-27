# Porting the web interface to gpui

Agent's desktop app moves from a web page in Tauri/CEF (`ade/web`, `ade/tauri`) to native gpui (`ade/src`), on
gpui-kit and gpui-fast. This page is the working agreement of the port; it goes away with `ade/web`'s desktop parts.

The result keeps **every function**, reads **the same stored data and settings**, and looks **the same to the pixel** as
the web interface. When the web does something odd, port the odd thing. Port behavior from the code, never from memory
of similar apps: read the whole web module (`ade/web/src/<x>.tsx`, its `.css`, its `.ts` model, its unit tests in
`ade/web/src/*.test.ts*`, its scenarios in `ade/web/e2e`) before you write its Rust. `plans/ade-t3-parity.md` lists what
the app must do.

## Where things run

- On the MacBook: reading, editing, git. Never a build, test, linter or app, not even a small one.
- On the Mac Studio, through `offload '<command>'` from the worktree's root, which mirrors the worktree there, runs the
  command and waits for one of two slots. The Studio's login shell is fish and its PATH is bare, so:

      offload "ulimit -n 10240; export PATH=\$HOME/.cargo/bin:\$HOME/.bun/bin:/opt/homebrew/bin:\$PATH; cd ade && cargo nextest run --locked -p ade"

  Run it in the foreground with a timeout of 600000 ms, or in the background when it may take longer. Write what a long
  command prints to a file and read the part you need. Batch your edits: a build costs minutes and others wait for the
  slot.
- Scratch files on the Studio carry the worktree's name (`/tmp/ade-gpui-<worktree>-…`).
- First thing in a new worktree: `git submodule update --init ade/assets/iconly` (the private Iconly Pro icons; never
  copy one into this repository).
- Commit to your own branch as you go (`wip: …`, ending with the attribution line you were given). Never push, never
  open a pull request, never touch another worktree, no `git stash`.

## The pieces to build with

- `gpui_kit::prelude::*` and `gpui_kit::{div, px, …}` are gpui; `gpui_kit::base` has unstyled primitives with the
  behavior, focus, keys and accessibility of each control. Use those for behavior and write the look yourself. Never use
  the styled `gpui_kit::component` for something a person sees, unless it draws nothing of its own.
  Source: `~/.cargo/git/checkouts/gpui-kit-a479cc3e35bdea51/263028c/crates/base/src`, docs in `website/docs/*.md`
  there; the skills in `.agents/skills/gpui-kit*` summarize them.
- `crate::look`: `look(cx)` holds every color token of the web by its name (`--surface-muted` is `surface_muted`) and the
  fonts; `fade(color, 0.3)` is Tailwind's `/30` and `color-mix(in srgb, X 30%, transparent)`; `mix`/`mix_srgb` mix two
  colors in oklab/sRGB; `text(element, weight, size, line)` is the `font` shorthand in px; `radius::*`, `duration::*`,
  `resting()/raised()/floating()` are the tokens of the same names. No color, font or radius is written as a number when
  a token has it.
- `crate::ui::kit::*` are the controls of `@rokartur/ui` 6.2.0 with the same names. `ui/kit/button.rs` is the example to
  follow: builder methods for the props, `Styled` where what the caller writes wins (the web's `className`),
  `ParentElement` for children.
- `.transition_colors(duration::FAST)` on an element with an id is the web's `transition` of colors and opacity
  (110 ms). Give it to everything that has one in the web. `gpui_kit::base::motion` has springs, keyframes and presence
  for the rest; all of them stop for reduced motion by themselves.
- `ui::icons::icon(name, size)` draws an icon by its Lucide name, in the text color of its parent.
- `ui::kit::{focus_ring, focus_visible}` draw the keyboard's focus as `web/src/focus.css` does.
- Text on the window is the system font at 16/24 px (`ui::root`); a popup (menu, popover, tooltip, dialog, everything in
  the browser's top layer) starts from Inter at 16/24 px weight 400 (`ui::popup`).
- `crate::host::{call, on, on_in}` call the host's commands and hear its events (the names are those of the web's
  `invoke` and `listen`), `crate::query` is TanStack Query (`query`, `watch`, `invalidate`, `set`), `crate::storage` is
  `localStorage` with the same keys and values, `crate::prefs` the device's preferences, `crate::i18n::{tr, tr_with}` the
  translations with the web's English text as the key, `crate::live` the live events of sessions.
- Clickable things have the pointer cursor, an accessible name and the keyboard's focus, as in the web.

`look::glass(element, cx)` is the ground of what floats, blurred by the glass setting. `look::elements::hook` names an
element for a theme's CSS (the names are `HOOKS` in `host/src/themes.rs`), and whatever asks the user something has
`look::elements::Asks` in it, which holds that CSS back. The interface's size and the View menu's zoom scale the whole
window, so a view counts in the pixels of a 16 px rem; `choice.fixed(size)` is for a size that must stay in real pixels.

Limits of the engine: no scaling of a single element (press shrink, zoom-in of a popup), no
filters, and `opacity` fades each shape alone instead of the group. Where the web fades a group with overlapping shapes,
mix the color it ends up as (see the disabled primary button). For the scale use the fade alone. `ade/vendor` holds our
copy of the engine: do not change it; say in your report what you needed from it.

## How the areas meet

Every folder of `src/ui/` already exists with the names other areas call, as placeholders that say "not ported yet".
Port into the folder and keep those names and arguments; when one cannot work as it is, change it, its callers, and say
so in the report.

- `ui::nav::go(Go::…, window, cx)` asks the window for anything that changes what it shows: a session, a tab, a page, a
  file, text for a composer. `nav::shown(window, cx)` is what it shows now, to read and observe. Never keep a handle to
  the workspace.
- A tab is a view with `ui::tabs::TabContent`: `status()` for its title and marks, `ask()` for what the window wants of
  it, `show()` when it comes to the front or goes. Its `Focusable` handle is the field that takes the keyboard.
- A dialog opens by its area's function from anywhere (`projects::add(window, cx)`), through `kit::dialog`.
- `ui::data` has the answers several areas share, with their keys; `query::invalidate(data::SESSIONS, cx)` asks again.
  `data::start` starts a session. An answer only one area needs stays in that area.
- `ui::drafts::Writer` keeps text that is typed and not sent; `drafts::flush` runs before a quit, a restart and a move
  to another window.
- `ui::keys::Command` is a command of the keymap by its id; `keys::hint(id, cx)` is the key a tooltip or menu shows. A
  view says where the keyboard is with `.key_context(…)`: `Terminal`, `Editor`, `Browser`, `Diff`, `Preview`, `Composer`,
  `Thread`, `Menu`, the names `keys-context.ts` reads from the page.

## Comparing with the web

A *piece* shows one component alone in both interfaces: `web/look/pieces/<name>.tsx` with the real web component and
`src/ui/pieces/<name>.rs` with ours, the same content at the same place. Optional `web/look/pieces/<name>.steps.ts` sets
the size and pictures after a hover, focus, click or key. From the worktree's root, on the MacBook:

    ade/web/look/piece.sh badge,kbd          # both sides, light and dark, prints what differs, fetches ade/web/look/.out
    ade/web/look/piece.sh badge gpui         # only ours again, against the last web picture
    python3 ade/web/look/sheet.py piece-badge-light [x y w h] [scale]   # web | gpui | diff in .out/sheet.png: read it

`.out/piece-<name>-light.web.txt` lists every box of the web side with its place, size, font and colors: read exact
numbers there instead of guessing from classes. Show every variant, size and state the app uses. A piece is done when
`differ` is about 0.1 % or less in every picture, or when you can name what the rest is (one level of color rounding,
subpixel glyph steps). Always look at the sheet yourself; a low number can hide a missing icon. Bigger parts of a window
make good pieces too: feed both sides the same made-up data. A new piece needs one line in `src/ui/pieces/mod.rs`.

Port the web module's unit tests with the code they cover. Behavior that needs a window is tested with
`#[gpui_kit::test]` and `TestAppContext` (see `src/ui/kit`, `gpui-kit/references/gpui/test.md`): keys, focus, clicks.

## The end to end tests

The 237 files of `ade/web/e2e` (about 1,570 tests) drive the native app now: `web/e2e/gpui` answers Playwright's `page`,
`locator` and `expect` from what a frame drew. They are the proof that every function stayed. From the worktree's root:

    ade/web/look/bench.sh check                        # cargo check of the checkout, uncommitted changes too
    ade/web/look/bench.sh land                         # merges your commits into ade-gpui-trunk when they compile with it
    ade/web/look/bench.sh wait                         # waits for the trunk's app and prints the unit tests that fail
    ade/web/look/e2e.sh "/sidebar.e2e -g 'renames'"    # waits for that app, runs your scenarios on it
    ADE_KEEP=1 ade/web/look/e2e.sh "…"                 # the same app again with the tests as they are now

The trunk is built once for everybody, over and over, with all unit tests: land small and often, fix what the trunk shows,
merge `ade-gpui-trunk` into your branch when a land conflicts. Nobody calls `offload` or `cargo` himself.

- A failure prints the window as roles, names, ids and texts. `getByRole`, `getByText` and `getByLabel` work through the
  accessible roles and names you give; so does everything a screen reader needs.
- What a test finds by a class, a test id or a `data-` attribute, name in the app: `.data("testid", "chat")`,
  `.data("thread", &id)`, `.data("class", "sb-title")` on the element. It costs nothing in a release. An element's id
  counts as its class and test id too.
- `page.evaluate` runs over stand-ins (`web/e2e/gpui/dom.ts`): texts, attributes, boxes, scroll, focus, `localStorage`,
  `invoke`. What it cannot answer throws `Unsupported`.
- Keep a test's assertions. Change a test only where it looks at the web's own machinery (computed styles, CSS, DOM
  events, CEF): then ask the same of the native app (`boundingBox`, a role, `getAttribute`), or, for colors and fonts,
  name the piece or scene that compares them and drop that line. Delete a test only when its whole subject is Chromium, and
  list it in the report. Never weaken a test to pass.
- A fix to `web/e2e/gpui` or `src/e2e.rs` that you need: make it, in a small commit of its own.

Whose files these are:

- sidebar: sidebar* (9 files) spaces-and-models app navigation empty-window agent-lifecycle
- thread: thread thread-details thread-process transcript activity child-approvals child-sessions approval-feedback serve serve-answer serve-events serve-event-details serve-history serve-information serve-tasks serve-end-session serve-follow-ups serve-cancel serve-mouse serve-transcript-input serve-session-settings serve-review serve-peers serve-harness serve-blood serve-lsp side-chat side-chat-ui side-chat-serve mcp-app mcp-app-codex media codex-visual limit-recovery plugin-status read-aloud-voices native-subagents provider-goals acp-checkpoint command-wake
- composer: composer-files composer-sources prompt-suggestion question serve-question-files secret-request serve-private serve-prv serve-picker serve-model-keys serve-model-preferences serve-effort-keys serve-speed serve-pr-mentions serve-commands serve-context serve-controls serve-skill-visibility paste-terminal primary-paste files-drop dictation voice voice-command voice-destinations voice-settings speech-dictionary microphone-linux
- settings: settings settings-scope appearance pane-appearance managed-policy keys-settings text-generators serve-preferences serve-defaults serve-terminal-preferences push-notification reduced-motion accessibility phones-hidden
- files: annotate document-preview file-comments file-launchers file-links file-preview files-format pdf local-page local-preview database remote-files preview-ports app-ports
- terminal, browser, device: terminal-* (8 files) agent-terminal serve-shell browser browser-tabs browser-web browser-import agent-browser devices history-swipe teardown window-input
- computers: environments environment-handoff portable-handoff delegate-machine ssh-host linked-hosts client-access external-mcp onboarding serve-fresh serve-fresh-ui serve-search-import
- projects: add-project folder-chooser project-actions project-settings projects worktrees serve-worktrees workspaces automations background serve-workflows workflow-cli
- review: diff-bench diff-large diff-patch review-actions review-git forge forge-actions forge-issues forge-private-drafts forge-watch thread-links agent-pull-requests onepassword-forge
- usage: usage usage-credits usage-hub diagnostics doctor provider-* (5 files) providers agent-accounts agent-defaults agent-mcp cli-custom-providers cli-mcp-launch opencode-server antigravity-* (3 files) mcp-sign-in mcp-gateway secret-provider tool-settings tool-settings-ui acp-login acp-models acp-registry acp-instance claude-integration codex-chatgpt codex-integration grok-build kiro-v3 muse-msp pi-rpc fx-acp serve-account-choice serve-device-accounts serve-custom-api serve-profiles serve-provider-routing serve-plugin-choices serve-dynamic
- bots: bots bots-acceptance
- desktop: desktop desktop-frontend desktop-links desktop-native os-layer os-links snapshot-native window-snapshot system-notification updates palette-navigation host-cli quit
- the window: window panel-failure panel-keys panel-layout panel-tabs keys keys-rules navigation-pages stability detach serve-panels migration mobile mobile-audio

## Code

- Small: no wrapper with one user, no option nobody sets, no file per function. A web workaround for the browser
  (portals, layout effects, hydration, resize observers, scroll anchoring) is not ported when gpui does not need it.
- English everywhere in the repository. Comments say why, not what, in full sentences; names come from `GLOSSARY.md`.
- Each area owns its folder `src/ui/<area>/`. Outside your own files change only what you must (a line in a registry),
  since others work beside you.
- `cargo fmt` your files and leave no warning in them before the last commit.

## The report

End with: the branch and its last commit; each part and its `differ` numbers; what you did not port or verify, plainly;
what you needed from files that are not yours.
