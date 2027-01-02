// The sections of the settings page: their names, groups, order and scope, and the rows the search knows. The five
// groups and the paths are T3 Code's (apps/web/src/components/settings/settingsSearch.ts at
// 3f4e5a218213c8885d9fe10f2c4478829385e5fc, Copyright (c) 2026 T3 Tools Inc., MIT license in
// public/licenses/t3-code-MIT.txt); the sections are the pages ADE had, each under the name its button had, and
// T3 Code's Chat, Devices and Sharing & access. Nothing of T3 Connect is listed. The app adds its own sections
// through `SettingsPage`'s `sections`.
import type { ReactNode } from "react";
import { msg } from "./internationalization";
import type { SettingField, SettingsView } from "./ipc";
import type { SettingsIconName } from "./settings-icons";
import { isReplacedField, keyWords } from "./settings-keys";
import type { SettingsSearchItem } from "./settings-search";

export type SettingsGroupId = "preferences" | "agents" | "code" | "connections" | "more";

/**
 * Whose settings a section edits: this device's alone, or the picked scope's. A "quiet" section is this device's too
 * and shows no scope, as in T3 Code, but holds a few keys a project or a linked computer can set: the scope shows
 * once a row's layers button led to a project, and while computers are linked.
 */
export type SettingsSectionScope = "device" | "quiet" | "scoped";

export interface SettingsSectionMeta {
  /** The last segment of the section's path, `/settings/<id>`. */
  readonly id: string;
  /** The English name on the section's button and in the breadcrumb. */
  readonly title: string;
  readonly group: SettingsGroupId;
  readonly icon: SettingsIconName;
  /** "scoped" when omitted. */
  readonly scope?: SettingsSectionScope;
  /** A detail page: it has no entry of its own, and its parent's entry is marked while it shows. */
  readonly parent?: string;
  /** Older paths and names that open this section. */
  readonly aliases?: readonly string[];
  /** The id of the section this one follows in the navigation; the last of its group when omitted. */
  readonly after?: string;
  /**
   * The titles of the generated pages of `SettingsView.pages` whose keys this section draws, those left out that
   * settings-keys.ts gives a home of their own.
   */
  readonly generated?: readonly string[];
  /** Rows of this section the search finds, each by the id of its element. */
  readonly search?: readonly Omit<SettingsSearchItem, "section">[];
}

/** What a section's `render` is given. */
export interface SettingsSectionContext {
  /** The project the page edits, or undefined at device scope and on a "device" section. */
  readonly project: string | undefined;
  /** The chat's project, whichever scope is picked. */
  readonly chatProject: string | undefined;
  /** The row or anchor a link or a search result asked for, without `#`. */
  readonly hash: string;
  readonly close: () => void;
  /** Opens another section, by id, path or name. */
  readonly open: (target: string) => void;
}

/**
 * A section the app hands to the page: diagnostics, devices, the web client, an integration. One whose `id` is a
 * built-in's takes that page over in place; a new one joins its group, after `after` when given.
 */
export interface SettingsSectionDefinition extends SettingsSectionMeta {
  /** The section's content, under the page's scope sentence and generated rows. */
  readonly render?: (context: SettingsSectionContext) => ReactNode;
  /** "fill" hands the section the whole column and its own scrolling. */
  readonly layout?: "page" | "fill";
  /** Whether Escape pressed inside the section is the section's own to handle. */
  readonly ownsEscape?: boolean;
  /**
   * The element of the page a link's anchor names where none has it as its id: a list whose rows carry another
   * mark, as the keybindings carry their command. Null while that element is not on the page.
   */
  readonly locate?: (page: HTMLElement, hash: string) => HTMLElement | null;
}

export const SETTINGS_GROUPS: readonly { id: SettingsGroupId; heading: string; headingHidden?: boolean }[] = [
  { id: "preferences", heading: msg("Preferences"), headingHidden: true },
  { id: "agents", heading: msg("Agents") },
  { id: "code", heading: msg("Code") },
  { id: "connections", heading: msg("Connections") },
  { id: "more", heading: msg("More"), headingHidden: true },
];

export const GENERAL_SECTION = "general";

// The search words of a row T3 Code has too are T3 Code's own, so its translators' words find the row in every
// language; a row only ADE has carries words of its own.
const BUILT_IN: readonly SettingsSectionDefinition[] = [
  {
    id: GENERAL_SECTION,
    title: msg("General"),
    group: "preferences",
    icon: "settings-2",
    scope: "quiet",
    generated: ["General", "Notifications"],
    aliases: ["notifications"],
    search: [
      {
        id: "navigation-entries",
        title: msg("Navigation entries"),
        searchTerms: [msg("hide show sidebar tabs pull requests issues usage"), msg("sidebar links navigation")],
      },
      {
        id: "project-grouping",
        title: msg("Project grouping"),
        searchTerms: [msg("combine matching repositories environments sidebar")],
      },
      {
        id: "project-order",
        title: msg("Project order"),
        searchTerms: [msg("sort projects sidebar manual created recent")],
      },
      {
        id: "thread-order",
        title: msg("Thread order"),
        searchTerms: [msg("sort projects sidebar manual created recent")],
      },
      {
        id: "working-shelf",
        title: msg("Working section"),
        searchTerms: [msg("hide fold running monitoring threads inbox sidebar shelf")],
      },
      {
        id: "boring-sidebar",
        title: msg("Boring sidebar (group by project)"),
        searchTerms: [msg("folders project tree classic sidebar")],
      },
      {
        // Shown only while the boring sidebar is on, so the search lands on that row.
        id: "boring-sidebar-multiline",
        targetId: "boring-sidebar",
        title: msg("Two-line folder rows"),
        searchTerms: [msg("boring sidebar folder rows multiline branch pull request details")],
      },
      {
        id: "thread-details",
        title: msg("Thread details"),
        searchTerms: [msg("customize order thread details sidebar tasks usage servers")],
      },
      {
        id: "agent-terminal-alerts",
        title: msg("Agent CLI activity"),
        searchTerms: [msg("notifications permissions terminal progress_bar OSC PushNotification")],
      },
      {
        id: "agent-shell",
        title: msg("Shell environment"),
        searchTerms: [
          msg("shell_snapshot login unix Bash /reload"),
          msg("Windows command shell pwsh powershell cmd restart"),
          msg("blood bgrep bfd bdu bjq bawk ripgrep rg fd jq awk"),
        ],
      },
      {
        id: "unpin-confirmation",
        title: msg("Unpin confirmation"),
        searchTerms: [msg("Confirmations"), msg("ask before thread pinned section")],
      },
      {
        id: "archive-confirmation",
        title: msg("Archive confirmation"),
        searchTerms: [msg("Confirmations"), msg("ask before thread second click inline action")],
      },
      {
        id: "delete-confirmation",
        title: msg("Delete confirmation"),
        searchTerms: [msg("Confirmations"), msg("ask before thread chat history")],
      },
      {
        id: "quit-confirmation",
        title: msg("Quit shortcut"),
        searchTerms: [msg("Confirmations"), msg("close exit hold double press direct keyboard shortcut")],
      },
      {
        id: "terminal-close-confirmation",
        title: msg("Terminal close confirmation"),
        // T3 Code leaves its second line of words in English.
        searchTerms: [msg("Confirmations"), "ask before delete stop process shell console history"],
      },
      {
        id: "usage-limits-show-used",
        title: msg("Show usage consumed"),
        searchTerms: [msg("Display"), msg("usage limits remaining allowance percent bars")],
      },
      {
        id: "language",
        title: msg("Language"),
        searchTerms: [
          msg(
            "locale translation english deutsch german español spanish français french português portuguese brasil brazilian chinese 中文 japanese 日本語 korean 한국어 russian русский swedish svenska sprache idioma langue 语言 言語 언어 язык",
          ),
          msg("polish polski interface language system default"),
        ],
      },
      {
        id: "time-format",
        title: msg("Time format"),
        searchTerms: [msg("timestamp clock locale system browser os 12 hour 24 hour")],
      },
    ],
  },
  {
    id: "appearance",
    title: msg("Appearance"),
    group: "preferences",
    icon: "palette",
    scope: "device",
    generated: ["Appearance"],
    // The appearance page closes its editor, then the page, on Escape.
    ownsEscape: true,
    search: [
      {
        id: "color-scheme",
        title: msg("Color scheme"),
        searchTerms: [msg("appearance light dark system mode")],
      },
      {
        id: "theme",
        title: msg("Themes"),
        searchTerms: [msg("appearance colors palette custom import")],
      },
      {
        id: "accent-color",
        title: msg("Accent color"),
        searchTerms: [
          msg("highlight tint buttons links selection red orange yellow green teal blue violet purple magenta pink"),
        ],
      },
      {
        id: "new-session-background",
        title: msg("New thread background"),
        searchTerms: [msg("backdrop wallpaper picture empty chat thread dither horizon space")],
      },
      {
        id: "app-icon",
        title: msg("App icon"),
        searchTerms: [msg("dock taskbar logo figure shape color eyes emotion mood face distance size")],
      },
      {
        id: "setting-appearance-contrast",
        title: msg("Contrast"),
        searchTerms: [msg("colors borders interface")],
      },
      {
        id: "setting-glass-opacity",
        title: msg("Glass opacity"),
        searchTerms: [msg("transparent transparency solid menus dialogs composer")],
      },
      {
        id: "shared-panel-width",
        title: msg("Shared panel width"),
        searchTerms: [msg("right side panel diff changes browser resize size every all threads")],
      },
      {
        id: "chat-width",
        title: msg("Chat width"),
        searchTerms: [msg("wide full width column layout messages composer monitor")],
      },
      {
        id: "html-preview-width",
        title: msg("HTML preview width"),
        searchTerms: [msg("wide full width inline page render chart dashboard artifact centered")],
      },
      {
        id: "thread-details-items",
        title: msg("Thread details"),
        searchTerms: [msg("customize order thread details sidebar tasks usage servers")],
      },
      {
        id: "sidebar-row-layout",
        title: msg("Sidebar thread rows"),
        searchTerms: [msg("customize layout items branch environment provider pull request time spacer")],
      },
      {
        id: "effort-display",
        title: msg("Effort display"),
        searchTerms: [msg("reasoning effort thinking bars graph word label level composer")],
      },
      {
        id: "math-rendering",
        title: msg("Render math"),
        searchTerms: [msg("latex tex katex equations formulas markdown")],
      },
      {
        id: "panel-animations",
        title: msg("Panel animations"),
      },
      {
        id: "environment-identification",
        title: msg("Environment identification"),
        searchTerms: [msg("dev nightly latest channel artwork pill label hide none")],
      },
      {
        id: "composer-context",
        title: msg("Composer context"),
      },
      {
        id: "high-contrast",
        title: msg("High contrast"),
        searchTerms: [msg("accessibility colors borders focus ring")],
      },
      {
        id: "reduce-motion",
        title: msg("Reduce motion"),
        searchTerms: [msg("accessibility animations system")],
      },
      {
        id: "interface-font",
        title: msg("Interface font"),
        searchTerms: [msg("typography family size system sans")],
      },
      {
        id: "prompt-font",
        title: msg("Prompt font"),
        searchTerms: [msg("typography family size composer input")],
      },
      {
        id: "code-font",
        title: msg("Code font"),
        searchTerms: [msg("Monospace font"), msg("typography family size monospace code blocks diffs file previews")],
      },
      {
        id: "terminal-font",
        title: msg("Terminal font"),
        searchTerms: [msg("typography family size monospace output")],
      },
      {
        id: "word-wrap",
        title: msg("Word wrap"),
        searchTerms: [msg("long lines code blocks diffs file previews")],
      },
      {
        id: "separate-fonts",
        title: msg("Separate fonts"),
        searchTerms: [msg("typography advanced prompt code terminal font family size individually")],
      },
      {
        id: "font-smoothing",
        title: msg("Font smoothing"),
        searchTerms: [msg("typography text grayscale anti aliasing macos thin")],
      },
      {
        id: "agent-terminal-display",
        title: msg("Agent CLI terminal"),
        searchTerms: [
          msg("terminal palette theme syntax_theme working_animation menu_rows group_tools footer_cost footer_account"),
        ],
      },
    ],
  },
  {
    // The device shortcut overrides the generated Enter sends setting until reset.
    id: "chat",
    title: msg("Chat"),
    group: "preferences",
    icon: "message-square-text",
    scope: "quiet",
    search: [
      {
        id: "agent-defaults-chat",
        title: msg("Reasoning effort"),
        searchTerms: [msg("thinking model high low medium minimal max")],
      },
      {
        id: "agent-subagents",
        title: msg("Agent subagents"),
        searchTerms: [
          msg("subagents concurrency implementation_effort max_running max_sessions model children StartSession"),
        ],
      },
      {
        id: "agent-compaction",
        title: msg("Context management"),
        searchTerms: [
          msg(
            "auto_compact precompute_compaction reserve_tokens condense.enabled automatic compaction background summaries reserved tokens old tool results",
          ),
        ],
      },
      {
        id: "agent-style",
        title: msg("Response style"),
        searchTerms: [msg("ponytail caveman ultracave megacave output_style Claude Code concise")],
      },
      {
        id: "show-skills-in-slash-menu",
        title: msg("Show skills in slash menu"),
        searchTerms: [msg("command menu dollar $ slash /")],
      },
      {
        id: "agent-editor",
        title: msg("Message editing"),
        searchTerms: [msg("vim editor mode key delay prompt")],
      },
      {
        id: "composer-rich-text",
        title: msg("Rich text composer"),
        searchTerms: [msg("live markdown formatting editor")],
      },
      {
        id: "resize-image-attachments",
        title: msg("Resize image attachments"),
        searchTerms: [msg("photos pictures scale 2000 pixels")],
      },
      {
        id: "send-shortcut",
        title: msg("Send shortcut"),
        searchTerms: [msg("enter multiline prompt new line composer")],
      },
      {
        id: "follow-up-behavior",
        title: msg("Follow-up behavior"),
        searchTerms: [msg("steer queue alternate message running turn")],
      },
      {
        id: "side-thread-open-target",
        title: msg("Open subagents and side chats in"),
        searchTerms: [
          msg("subagent side chat linked thread click right panel side panel main view command ctrl middle click"),
        ],
      },
      {
        id: "file-link-open-target",
        title: msg("Open file links in"),
        searchTerms: [msg("click file path chip preview dialog popup modal right panel side panel")],
      },
      {
        id: "open-threads-at-last-user-message",
        title: msg("Open threads at your last message"),
        searchTerms: [msg("scroll position anchor jump bottom end last message reply start reading")],
      },
      {
        id: "screen-reader-announcements",
        title: msg("Screen reader announcements"),
        searchTerms: [
          msg(
            "accessibility a11y screen reader nvda jaws voiceover orca narrator speech announce read aloud messages activity steps",
          ),
        ],
      },
      {
        id: "screen-reader-window-title",
        title: msg("Screen reader window title"),
        searchTerms: [
          msg(
            "accessibility a11y screen reader nvda jaws voiceover orca narrator window title tab title alt tab taskbar thread status order working approval",
          ),
        ],
      },
    ],
  },
  {
    id: "diffs",
    title: msg("Diffs & pull requests"),
    group: "preferences",
    icon: "file-diff",
    scope: "device",
    search: [
      {
        id: "diffs-in-chat",
        title: msg("Diffs in chat"),
        searchTerms: [msg("hide show inline diff changed lines under edit tool call inline_diffs")],
      },
      {
        id: "diff-layout",
        title: msg("Diff layout"),
        searchTerms: [msg("stacked split side by side unified inline view")],
      },
      {
        id: "hide-whitespace-changes",
        title: msg("Hide whitespace changes"),
        searchTerms: [msg("diff ignore spaces edits default")],
      },
      {
        id: "default-diff-file-state",
        title: msg("Default diff file state"),
        searchTerms: [msg("collapsed expanded collapse expand files pull request pr code tab")],
      },
      {
        id: "diff-color-scheme",
        title: msg("Diff colors"),
        searchTerms: [msg("red green blue orange additions deletions changes counts palette colorblind")],
      },
      {
        id: "proactive-panels",
        title: msg("Open the Subagents panel automatically"),
        searchTerms: [msg("proactive panels timeline agent activity")],
      },
      {
        id: "pull-request-link-target",
        title: msg("Open pull requests in Agent"),
        searchTerms: [msg("browser github link external in app panel click pr")],
      },
    ],
  },
  {
    id: "voice",
    title: msg("Voice"),
    group: "preferences",
    icon: "mic",
    scope: "device",
    search: [
      {
        id: "voice-transcription-destination",
        title: msg("Transcribe with"),
        searchTerms: [msg("Voice input"), msg("dictation microphone speech to text engine")],
      },
      {
        id: "speech-language",
        title: msg("Transcription language"),
        searchTerms: [msg("speech voice translate english auto detect")],
      },
      {
        id: "speech-dictionary",
        title: msg("Your dictionary"),
        searchTerms: [msg("speechCustomWords spelling aliases")],
      },
      {
        id: "speech-post-processing",
        title: msg("Clean up transcripts"),
        searchTerms: [
          msg("Transcript cleanup"),
          msg("Cleanup model"),
          msg("Cleanup instructions"),
          msg("Correction cue"),
          msg("Find local Ollama models"),
          msg("Cleaning transcript…"),
          msg("Skip"),
        ],
      },
      {
        id: "voice-raw-audio",
        title: msg("Raw audio"),
        searchTerms: [msg("rawAudio microphone WAV attachment")],
      },
      {
        id: "voice-microphones",
        title: msg("Microphone"),
        searchTerms: [msg("Microphone priority"), msg("Refresh microphones")],
      },
      {
        id: "microphone-test",
        title: msg("Test microphone"),
        searchTerms: [msg("Test transcription")],
      },
      {
        id: "dictation-shortcut-mode",
        title: msg("Dictation shortcut"),
        searchTerms: [msg("voiceShortcutMode keyboard hotkey auto hold toggle")],
      },
      {
        id: "voice-look",
        title: msg("Recording effect"),
        searchTerms: [msg("voiceLook characters dots animation")],
      },
      {
        id: "speech-translate-to-english",
        title: msg("Translate to English"),
        searchTerms: [msg("speech voice translate english auto detect")],
      },
      {
        id: "speech-silence-filtering",
        title: msg("Silence filtering"),
        searchTerms: [msg("Install Silero VAD (885 KB)")],
      },
      {
        id: "remove-filler-words",
        title: msg("Remove filler words"),
        searchTerms: [msg("Transcript cleanup")],
      },
      {
        id: "voice-streaming",
        title: msg("Streaming transcription"),
        searchTerms: [msg("speechStreaming")],
      },
      {
        id: "voice-acceleration",
        title: msg("Hardware"),
        searchTerms: [msg("speechAcceleration CPU GPU Whisper")],
      },
      {
        id: "voice-unload",
        title: msg("Unload model"),
        searchTerms: [msg("Unload now"), msg("speechModelUnloadTimeout")],
      },
      {
        id: "speech-models",
        title: msg("Transcription models"),
        searchTerms: [
          msg("Use existing"),
          msg("Filter by language"),
          msg("Handy Hugging Face GGML"),
          msg("speech voice stt download whisper parakeet canary moonshine accuracy speed benchmark languages"),
        ],
      },
      {
        id: "speech-project-dictionary",
        title: msg("Project dictionary"),
        searchTerms: [msg("speechProjectCustomWords spelling aliases")],
      },
      {
        id: "read-aloud",
        title: msg("Read aloud"),
        searchTerms: [
          msg("text to speech speak speed skip code blocks"),
          msg("Speech provider"),
          msg("System voice"),
          msg("Word timing"),
          msg("Local voices"),
          "Grok TTS OpenRouter ElevenLabs Kokoro Qwen3-TTS Piper Kitten TTS Pocket TTS",
        ],
      },
    ],
  },
  {
    id: "providers",
    title: msg("Providers"),
    group: "agents",
    icon: "bot",
    scope: "device",
    search: [
      {
        id: "usage-providers",
        title: msg("Usage providers"),
        searchTerms: ["CLIProxyAPI", "Add hub", "Management key", "HTTP quota"],
      },
      {
        id: "agent-providers",
        targetId: "settings-page-providers",
        title: msg("Agent providers"),
        searchTerms: [msg("agents cli install sign in subscription api key models usage limit fallback")],
      },
      {
        id: "agent-account-rules",
        title: msg("Accounts and limits"),
        searchTerms: [msg("accounts start_on switch_at_percent threshold soonest reset least used usage limit")],
      },
      {
        id: "agent-accounts",
        title: msg("Agent account limits"),
        searchTerms: [msg("accounts fallback_model when_all_over_limit default provider least-used block")],
      },
      {
        id: "agent-headroom_env",
        title: msg("Headroom service"),
        searchTerms: [msg("headroom_env HEADROOM_TOOL_SEARCH service environment")],
      },
      {
        id: "agent-custom-providers",
        title: msg("Custom CLI providers"),
        searchTerms: [msg("custom_providers endpoint model api_key_env base_url responses messages chat completions")],
      },
      {
        id: "agent-defaults-providers",
        title: msg("Models and generation"),
        searchTerms: [msg("default small image model speed fast ultrafast message threads prompt cache lifetime")],
      },
      {
        id: "agent-preferences",
        targetId: "settings-page-providers",
        title: msg("Agent preferences"),
        searchTerms: [msg("provider order sort models web search context windows headroom proxy url token")],
      },
    ],
  },
  {
    id: "bots",
    title: msg("Bots"),
    group: "agents",
    icon: "users",
    scope: "device",
    search: [
      {
        id: "bots",
        title: msg("Bots"),
        searchTerms: [msg("captains team inbox calendar active work grok import read-only")],
      },
    ],
  },
  {
    id: "tools",
    title: msg("Tools"),
    group: "agents",
    icon: "plug",
    aliases: ["mcp-servers", "mcp", "MCP servers"],
    search: [
      {
        id: "agent-defaults-tools",
        title: msg("Agent permissions"),
        searchTerms: [msg("reviewer model rules deny ask allow shell sandbox network")],
      },
      {
        id: "agent-search",
        title: msg("Web search"),
        searchTerms: [msg("web_search_max_uses paid Anthropic searches per request")],
      },
      {
        id: "agent-memory",
        title: msg("Instructions and memory"),
        searchTerms: [
          msg(
            "memory_mode context_source instruction_excludes claudeMdExcludes glob imports MEMORY.md CLAUDE.md .agents .claude",
          ),
        ],
      },
      {
        id: "tools-lsp",
        title: msg("Language servers"),
        searchTerms: [msg("lsp diagnostics compiler root markers extensions")],
      },
      { id: "tools-hooks", title: msg("Startup commands"), searchTerms: [msg("on_start hooks script shell command")] },
      {
        id: "tool-permissions",
        targetId: "settings-page-tools",
        title: msg("Skills and plugins"),
        searchTerms: [msg("tools skills plugins permissions approve allow mcp servers agent files codex html project")],
      },
      {
        id: "add-mcp-server",
        title: msg("Add an MCP server"),
        searchTerms: [msg("model context protocol command arguments http url remove server")],
      },
    ],
  },
  {
    id: "instructions",
    title: msg("Skills and instructions"),
    group: "agents",
    icon: "book-open",
    layout: "fill",
    aliases: ["skills"],
    search: [
      {
        id: "agent-documents",
        targetId: "settings-page-instructions",
        title: msg("Skills and instructions"),
        searchTerms: [
          msg(
            "SYSTEM.md APPEND_SYSTEM.md AGENTS.md CLAUDE.md SKILL.md MEMORY.md system prompt rules edit create delete",
          ),
        ],
      },
    ],
  },
  {
    id: "threads",
    title: msg("Threads"),
    group: "agents",
    icon: "messages-square",
    // Only another computer sends "Agents" (host/src/linked_hosts/settings.rs): the starting mode of each agent there.
    generated: ["Wake", "Threads", "Sessions", "Agents"],
    aliases: ["wake"],
    search: [
      { id: "default-model", title: msg("Model"), searchTerms: [msg("default model new threads")] },
      {
        id: "default-permissions",
        title: msg("Permissions"),
        searchTerms: [msg("permission mode ask allow accept edits auto full access")],
      },
      {
        id: "fallback-model",
        title: msg("Fallback model"),
        searchTerms: [msg("model out of usage limit another provider backup")],
      },
      {
        id: "agent-prune_sessions",
        title: msg("Saved CLI sessions"),
        searchTerms: [msg("prune_sessions delete inactive sessions retention")],
      },
      {
        id: "auto-settle-inactive-threads",
        title: msg("Auto-settle inactive threads"),
        searchTerms: [msg("sidebar inactivity days no activity automatically")],
      },
      {
        id: "keep-threads-with-pull-requests",
        // The row is folded away while inactive threads do not settle.
        targetId: "auto-settle-inactive-threads",
        title: msg("Keep threads with a PR"),
        searchTerms: [msg("pull request inactivity auto-settle merge close sidebar")],
      },
      {
        id: "auto-settle-merged-threads",
        title: msg("Auto-settle merged threads"),
        searchTerms: [msg("pull request merge closed automatically sidebar")],
      },
      {
        id: "pull-request-cards",
        title: msg("Pull request cards"),
        searchTerms: [msg("sidebar branch checks watched pull request")],
      },
      {
        id: "text-generation-model",
        title: msg("Text generation model"),
        searchTerms: [msg("generated thread titles source control content default provider")],
      },
      {
        id: "thread-title-instructions",
        title: msg("Thread title instructions"),
        searchTerms: [msg("generated thread titles prompt custom style naming rename regenerate")],
      },
      {
        id: "snooze-limited-threads",
        title: msg("Snooze until limits reset"),
        searchTerms: [msg("snoozeLimitedThreads usage limits reset")],
      },
      {
        id: "auto-resume-limited-threads",
        title: msg("Resume after usage limits"),
        searchTerms: [msg("autoResumeLimitedThreads retry usage limits reset")],
      },
      {
        id: "snooze-options",
        title: msg("Snooze options"),
        searchTerms: [msg("snooze presets times later tonight tomorrow next week remind")],
      },
      {
        // Under the page's Advanced; `live` is the mode only ADE has.
        id: "response-streaming",
        title: msg("Response streaming"),
        searchTerms: [
          msg("output token paragraph buffered wait turn legacy"),
          msg("live streaming text as it arrives"),
        ],
      },
    ],
  },
  {
    id: "devices",
    title: msg("Devices"),
    group: "agents",
    icon: "smartphone",
    scope: "device",
    search: [
      {
        id: "device-hub",
        title: msg("Use devices"),
        searchTerms: [msg("device hub simulator emulator ios android install start version")],
      },
      {
        id: "agent-device-access",
        title: msg("Agents can use devices"),
        searchTerms: [msg("allow simulator emulator ios android drive tools sessions")],
      },
      {
        id: "device-sources",
        title: msg("Device sources"),
        searchTerms: [msg("machine over ssh remote mac identity file connection local simulators")],
      },
      {
        id: "device-platform-support",
        title: msg("Local simulators"),
        searchTerms: [msg("simulator support xcode android studio sdk avd runtime")],
      },
    ],
  },
  {
    id: "scheduled-tasks",
    title: msg("Scheduled tasks"),
    group: "agents",
    icon: "calendar-clock",
    aliases: ["automations", "tasks"],
    search: [
      {
        id: "automations",
        targetId: "scheduled-tasks",
        title: msg("Automations"),
        searchTerms: [msg("schedule cron webhook recurring runs tasks")],
      },
      {
        id: "webhook-listener",
        title: msg("Receive webhooks on this computer"),
      },
    ],
  },
  {
    id: "projects",
    title: msg("Projects"),
    group: "code",
    icon: "panels-top-left",
    generated: ["Scripts"],
    aliases: ["project-scripts", "Project scripts", "scripts"],
    search: [
      {
        id: "project-overview",
        targetId: "settings-page-projects",
        title: msg("Project overview"),
        searchTerms: [
          msg("project name rename icon emoji monogram pin archive checkouts repositories folders worktrees approve"),
        ],
      },
      {
        id: "import-projects",
        title: msg("Import projects and their threads"),
        searchTerms: [msg("welcome page import existing threads agents")],
      },
      {
        id: "project-scripts",
        title: msg("Project scripts"),
        searchTerms: [msg("project actions setup script run script commands")],
      },
    ],
  },
  {
    id: "source-control",
    title: msg("Source control & issues"),
    group: "code",
    icon: "git-branch",
    aliases: ["git", "forge", "Source control"],
    search: [
      {
        id: "automatic-pull",
        title: msg("Automatically pull"),
        searchTerms: [msg("auto pull default branch current checkout fast forward upstream")],
      },
      {
        id: "remove-agent-credits-on-merge",
        title: msg("Remove agent credits when merging"),
        searchTerms: [msg("squash commit message co-author attribution claude codex")],
      },
      {
        id: "pull-request-merge-method",
        title: msg("Default merge method"),
        searchTerms: [msg("pull request merge squash rebase last selected")],
      },
      {
        id: "version-control",
        title: msg("Version Control"),
        searchTerms: [msg("git scan rescan discovery")],
      },
      {
        id: "source-control-hosts",
        title: msg("Source control providers"),
        searchTerms: [
          msg("github gitlab forgejo bitbucket azure devops gitcafe origin tanstack token sign in"),
          msg("bitbucket data center server stash self-hosted"),
        ],
      },
      {
        id: "source-control-add-host",
        title: msg("Self-hosted host"),
        searchTerms: [msg("github enterprise gitlab forgejo domain")],
      },
      {
        id: "source-control-accounts",
        title: msg("Accounts by owner"),
        searchTerms: [msg("github account login organization repository")],
      },
      {
        id: "issue-trackers",
        title: msg("Issue trackers"),
        searchTerms: [msg("linear jira issues tracker team api key connect bind project")],
      },
      {
        id: "source-control-writing-style",
        title: msg("Commit and pull request writing"),
        searchTerms: [
          msg(
            "repository conventions conventional commits custom instructions commit messages change pr pull request merge request titles descriptions body style prompt write my own",
          ),
        ],
      },
      {
        id: "review-guides",
        title: msg("Review guides (beta)"),
        searchTerms: [msg("pull request pr guided review guide tour beta experimental")],
      },
      {
        id: "follow-change-request-templates",
        title: msg("Follow pull request templates"),
        searchTerms: [msg("repository pr pull request merge request change request description structure")],
      },
      {
        id: "source-control-writer-model",
        title: msg("Source control writer model"),
        searchTerms: [msg("override generated commit change request pr titles descriptions branch bookmark")],
      },
    ],
  },
  {
    id: "worktrees",
    title: msg("Worktrees"),
    group: "code",
    icon: "folder-tree",
    generated: ["Worktree"],
    aliases: ["worktree"],
    search: [
      {
        id: "fast-worktree-checkout",
        title: msg("Fast worktree checkout"),
        searchTerms: [msg("APFS cache copy-on-write Git macOS")],
      },
      {
        id: "worktree-cleanup",
        title: msg("Worktree cleanup"),
        searchTerms: [
          msg("Automatic worktree cleanup"),
          msg("Delete worktrees with deleted threads"),
          msg("Delete merged worktrees"),
          msg("Delete inactive worktrees"),
          msg("Delete settled worktrees"),
          msg("Delete unchanged worktrees"),
          msg(
            "disk storage automatic delete deleted archived threads old inactive merged settled unchanged worktrees retention days project inherit off custom",
          ),
        ],
      },
      {
        id: "worktree-keep-when",
        title: msg("Keep worktrees with local changes"),
        searchTerms: [msg("any local files uncommitted changes edited tracked files ignored env build output cleanup")],
      },
    ],
  },
  {
    id: "connections",
    title: msg("Environments"),
    group: "connections",
    icon: "server",
    scope: "device",
    aliases: ["environments"],
    search: [
      {
        id: "local-environment",
        targetId: "local-environment",
        title: msg("Local environment"),
        searchTerms: [msg("turn off on disable enable local server agents remote only restart"), msg("Remote only")],
      },
      {
        id: "default-environment",
        targetId: "default-environment",
        title: msg("Default environment"),
        searchTerms: [msg("computer host new thread remote")],
      },
      {
        id: "remote-environments",
        targetId: "remote-environments",
        title: msg("Environments"),
        searchTerms: [msg("add pair backend host code ssh config agent tunnel saved")],
      },
      {
        id: "linked-environments",
        targetId: "linked-environments",
        title: msg("Linked environments"),
        searchTerms: [msg("link peer another machine vps agents work there handoff pairing code")],
      },
      {
        id: "load-balancing",
        targetId: "load-balancing",
        title: msg("Load balancing"),
        searchTerms: [msg("spread threads computers host weight capacity")],
      },
    ],
  },
  {
    // Who may reach this computer: its own pairing links and paired devices, which need no account and no tunnel.
    id: "access",
    title: msg("Sharing & access"),
    group: "connections",
    icon: "shield-check",
    scope: "device",
    aliases: ["client-access", "Client access", "clients"],
    search: [
      {
        id: "authorized-clients",
        targetId: "authorized-clients",
        title: msg("Clients"),
        searchTerms: [
          msg(
            "connections server backend local remote access administrative permissions scope pairing links qr code authorized clients sessions revoke endpoint",
          ),
        ],
      },
      {
        id: "client-access",
        targetId: "client-access",
        title: msg("Client access"),
        searchTerms: [msg("port address reachable at other devices phone browser")],
      },
      {
        id: "network-access",
        targetId: "network-access",
        title: msg("Network access"),
        searchTerms: [msg("expose backend remote pairing local machine interfaces host restart")],
      },
      {
        id: "terminal-access",
        targetId: "terminal-access",
        title: msg("Terminal access"),
        searchTerms: [msg("shell commands device paired terminals")],
      },
      {
        id: "mcp-url",
        targetId: "mcp-url",
        title: msg("MCP URL"),
        searchTerms: [
          msg("Use Agent in another app (MCP)"),
          msg("outside agents chatgpt claude codex hosted bot oauth server address copy"),
        ],
      },
      {
        id: "webhooks",
        targetId: "webhooks",
        title: msg("Event webhooks"),
        searchTerms: [msg("receiver events thread finished subscription")],
      },
      {
        id: "tailnet-devices",
        targetId: "tailnet-devices",
        title: msg("Tailnet devices"),
        searchTerms: [msg("tailscale serve magicdns endpoint remote secure network")],
      },
    ],
  },
  {
    id: "environment",
    title: msg("Environment variables"),
    group: "connections",
    icon: "variable",
    generated: ["Environment"],
    // Secrets is a page only while a secret provider can be used; the link leads here where it is not.
    aliases: ["env", "Environment", "secrets"],
  },
  {
    // The app's own section takes this place over and brings its rows (settings-maintenance.tsx): this entry keeps
    // the place.
    id: "maintenance",
    title: msg("Maintenance"),
    group: "more",
    icon: "wrench",
  },
  {
    id: "labs",
    title: msg("Labs"),
    group: "more",
    icon: "flask-conical",
    aliases: ["beta"],
    search: [
      {
        id: "agent-rtk",
        title: msg("Command output"),
        searchTerms: [msg("rtk Bash token savings")],
      },
      {
        id: "background-compaction-beta",
        title: msg("Background compaction"),
        searchTerms: [msg("claude context compaction idle cache tokens usage summary resume")],
      },
      {
        id: "delete-old-tool-calls",
        title: msg("Delete old tool calls"),
        searchTerms: [msg("beta database size disk storage cleanup retention tool output reasoning")],
      },
      {
        id: "fold-background-updates",
        title: msg("Fold background updates"),
        searchTerms: [msg("beta collapse hide subagent review pull request watch status replies chat")],
      },
      {
        id: "mcp-gateway-beta",
        title: msg("MCP gateway"),
        searchTerms: [msg("model context protocol command arguments http url remove server")],
      },
      {
        id: "workflows-beta",
        targetId: "workflows",
        title: msg("Workflows"),
        searchTerms: [msg("beta workflow durable runs automation steps schedule webhook folder")],
      },
      {
        id: "workflow-skipped-runs",
        targetId: "workflows",
        title: msg("Skipped runs kept"),
        searchTerms: [msg("workflow history retention delete old skipped runs webhook")],
      },
      {
        id: "thread-groups",
        title: msg("Thread groups"),
        searchTerms: [
          msg(
            "beta group related threads sidebar machines add to group move to group organize by topic projects forks subagents",
          ),
        ],
      },
      {
        // Shown only while thread groups are on, so the search lands on that row.
        id: "thread-group-tint",
        targetId: "thread-groups",
        title: msg("Group color background"),
        searchTerms: [msg("beta thread group tint colour background highlight sidebar")],
      },
      {
        id: "broadcast-mode",
        title: msg("Broadcast mode"),
        searchTerms: [msg("streaming screen sharing privacy secrets")],
      },
      {
        id: "thread-popout-windows",
        title: msg("Thread pop-out windows"),
        searchTerms: [msg("beta popout pop out detach floating standalone thread window")],
      },
    ],
  },
  {
    id: "about",
    title: msg("About"),
    group: "more",
    icon: "info",
    scope: "device",
    search: [
      {
        id: "app-version",
        title: msg("Version"),
        searchTerms: [msg("about check for updates download install upgrade release")],
      },
      {
        id: "update-track",
        title: msg("Update track"),
        searchTerms: [msg("release channel stable latest nightly prerelease")],
      },
      {
        // The update of the CLI that agent serve runs, which the updates block draws.
        id: "agent-cli-update",
        title: msg("Agent CLI"),
        searchTerms: [msg("update cli agent serve upgrade output stop")],
      },
      {
        id: "update-everything",
        title: msg("Update everything"),
        searchTerms: [msg("update app cli providers machines all at once")],
      },
      {
        // The desktop integration's row, an element of its own under T3 Code's id.
        id: "cli-command",
        title: msg("CLI command"),
        searchTerms: [msg("cli terminal shell path install command line")],
      },
      {
        id: "welcome-page",
        title: msg("Welcome page"),
        searchTerms: [msg("onboarding setup first run getting started agents import projects")],
      },
      {
        id: "open-source-licenses",
        title: msg("Open source licenses"),
        searchTerms: [msg("Legal"), msg("Third-party notices")],
      },
    ],
  },
  {
    id: "open-source-licenses",
    title: msg("Open source licenses"),
    group: "more",
    icon: "scale",
    scope: "device",
    parent: "about",
    aliases: ["licenses"],
  },
  {
    id: "archive",
    title: msg("Archive"),
    group: "more",
    icon: "archive",
    aliases: ["archived"],
    search: [
      {
        id: "archived-threads",
        targetId: "settings-page-archive",
        title: msg("Archived threads"),
        searchTerms: [msg("archive restore unarchive delete old threads")],
      },
    ],
  },
];

/** The sections the page has by itself; Devices only while the phone options are on (phones.ts). */
export function builtInSections({ phones }: { phones: boolean }): readonly SettingsSectionDefinition[] {
  return phones ? BUILT_IN : BUILT_IN.filter((section) => section.id !== "devices");
}

/** `base` with the app's sections: one with a known id replaces that section in place, a new one joins its group. */
export function mergeSections<Section extends SettingsSectionMeta>(
  base: readonly Section[],
  extra: readonly Section[] | undefined,
): readonly Section[] {
  if (!extra?.length) return base;
  const merged = [...base];
  for (const section of extra) {
    const at = merged.findIndex((known) => known.id === section.id);
    if (at >= 0) {
      merged[at] = section;
      continue;
    }
    const after = section.after === undefined ? -1 : merged.findIndex((known) => known.id === section.after);
    if (after >= 0) merged.splice(after + 1, 0, section);
    else merged.push(section);
  }
  return merged;
}

/** A path segment for a generated page's title: "Sidebar card" is `sidebar-card`. */
function slug(title: string) {
  return (
    title
      .trim()
      .toLowerCase()
      .replace(/[^a-z0-9]+/g, "-")
      .replace(/^-+|-+$/g, "") || "page"
  );
}

export function sectionForGenerated<Section extends SettingsSectionMeta>(
  sections: readonly Section[],
  title: string,
): Section | undefined {
  return sections.find((section) => section.generated?.includes(title));
}

/** `sections`, and a section for each generated page none of them draws: a group the schema gained since. */
export function withGeneratedSections<Section extends SettingsSectionMeta>(
  sections: readonly Section[],
  view: SettingsView | undefined,
): readonly (Section | SettingsSectionMeta)[] {
  const missing = (view?.pages ?? []).filter((page) => !sectionForGenerated(sections, page.title));
  if (missing.length === 0) return sections;
  const taken = new Set(sections.map((section) => section.id));
  const added: SettingsSectionMeta[] = [];
  for (const page of missing) {
    let id = slug(page.title);
    while (taken.has(id)) id += "-settings";
    taken.add(id);
    added.push({ id, title: page.title, group: "preferences", icon: "settings-2", generated: [page.title] });
  }
  return [...sections, ...added];
}

/** What `section` draws of another computer's `pages`: the keys with words of their own, and its pages of keys without. */
export function sectionOfRemote<Page extends { readonly title: string; readonly fields: readonly SettingField[] }>(
  section: SettingsSectionMeta,
  pages: readonly Page[],
) {
  return {
    keys: pages.flatMap((page) => page.fields).filter((field) => keyWords(field.path)?.section === section.id),
    pages: pages
      .filter((page) => section.generated?.includes(page.title))
      .map((page) => ({ ...page, fields: page.fields.filter((field) => !keyWords(field.path)) }))
      .filter((page) => page.fields.length > 0),
  };
}

export interface SettingsNavGroup<Section extends SettingsSectionMeta = SettingsSectionMeta> {
  readonly heading: string;
  readonly headingHidden?: boolean;
  readonly sections: readonly Section[];
}

/** The navigation: T3 Code's five groups in order, each with its sections, detail pages left out. */
export function settingsNavGroups<Section extends SettingsSectionMeta>(
  sections: readonly Section[],
): readonly SettingsNavGroup<Section>[] {
  return SETTINGS_GROUPS.map((group) => ({
    heading: group.heading,
    ...(group.headingHidden ? { headingHidden: true } : {}),
    sections: sections.filter((section) => section.group === group.id && !section.parent),
  })).filter((group) => group.sections.length > 0);
}

/** A section's English name by its id; empty for an id nothing has. */
export function sectionLabel(sections: readonly SettingsSectionMeta[], id: string): string {
  return sections.find((section) => section.id === id)?.title ?? "";
}

/** The entry marked in the navigation while `id` shows: its own, or its parent's for a detail page. */
export function navigationEntry(sections: readonly SettingsSectionMeta[], id: string): string {
  return sections.find((section) => section.id === id)?.parent ?? id;
}

/** The element id of a generated key's row: its path, safe in an id and in a link's hash. */
export function fieldAnchor(path: readonly string[]): string {
  return `setting-${path.map((part) => part.replace(/[^A-Za-z0-9_.:]+/g, "_")).join("-")}`;
}

/** A list or a map, which a menu or a page elsewhere edits; it folds under Advanced. The environment has its own page. */
export function isAdvancedField(field: SettingField): boolean {
  return field.path[0] !== "env" && typeof field.value === "object" && field.value !== null;
}

/** The rows of `sections` the search knows. */
export function sectionSearchItems(sections: readonly SettingsSectionMeta[]): SettingsSearchItem[] {
  return sections.flatMap((section) => (section.search ?? []).map((item) => ({ ...item, section: section.id })));
}

/** The rows of the built-in sections. */
export function builtInSearchItems(): SettingsSearchItem[] {
  return sectionSearchItems(BUILT_IN);
}

/** A row for every key of the generated pages, found by its title and by its name in settings.json. */
export function generatedSearchItems(
  view: SettingsView | undefined,
  sections: readonly SettingsSectionMeta[],
): SettingsSearchItem[] {
  return (view?.pages ?? []).flatMap((page) => {
    const section = sectionForGenerated(sections, page.title)?.id ?? slug(page.title);
    return page.fields
      .filter((field) => !isReplacedField(field))
      .map((field) => {
        const words = keyWords(field.path);
        return {
          id: fieldAnchor(field.path),
          title: words?.title ?? field.label,
          section: words?.section ?? section,
          searchTerms: [...(words?.search ? [words.search] : []), field.path.join("."), field.path.join(" ")],
        };
      });
  });
}
