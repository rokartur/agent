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
import type { SettingsSearchItem } from "./settings-search";

export type SettingsGroupId = "preferences" | "agents" | "code" | "connections" | "more";

/**
 * Whose settings a section edits: this device's alone, the picked scope's (the device or the chat's project), or the
 * project's alone. A "project" section is listed only while the chat has a project and always edits that project.
 */
export type SettingsSectionScope = "device" | "scoped" | "project";

export interface SettingsSectionMeta {
  /** The last segment of the section's path, `/settings/<id>`. */
  readonly id: string;
  /** The English name on the section's button and in the breadcrumb. */
  readonly title: string;
  readonly group: SettingsGroupId;
  readonly icon: SettingsIconName;
  /** "scoped" when omitted. A "device" section shows no scope to pick; a "project" one needs a project. */
  readonly scope?: SettingsSectionScope;
  /** A detail page: it has no entry of its own, and its parent's entry is marked while it shows. */
  readonly parent?: string;
  /** Older paths and names that open this section. */
  readonly aliases?: readonly string[];
  /** The id of the section this one follows in the navigation; the last of its group when omitted. */
  readonly after?: string;
  /** The title of the generated page of `SettingsView.pages` whose keys this section draws. */
  readonly generated?: string;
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
  /** "fill" hands the section the whole column and its own scrolling, as Tools takes it. */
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
    generated: "General",
    search: [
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
        id: "navigation-entries",
        title: msg("Navigation entries"),
        searchTerms: [msg("hide show sidebar tabs pull requests issues usage"), msg("sidebar links navigation")],
      },
      {
        id: "diff-layout",
        title: msg("Diff layout"),
        searchTerms: [msg("Stacked or side-by-side lines")],
      },
      { id: "diff-color-scheme", title: msg("Diff colors"), searchTerms: [msg("Colors for added and removed lines")] },
      {
        id: "hide-whitespace-changes",
        title: msg("Hide whitespace changes"),
        searchTerms: [msg("Ignore whitespace when comparing files.")],
      },
      {
        id: "default-diff-file-state",
        title: msg("Collapse files by default"),
        searchTerms: [msg("Start with file names and expand files as needed.")],
      },
      {
        id: "thread-details-items",
        title: msg("Thread details items"),
        searchTerms: [msg("customize order thread details sidebar tasks usage servers")],
      },
      {
        id: "unpin-confirmation",
        targetId: "confirmations",
        title: msg("Unpin confirmation"),
        searchTerms: [msg("Confirmations"), msg("ask before thread pinned section")],
      },
      {
        id: "archive-confirmation",
        targetId: "confirmations",
        title: msg("Archive confirmation"),
        searchTerms: [msg("Confirmations"), msg("ask before thread second click inline action")],
      },
      {
        id: "delete-confirmation",
        targetId: "confirmations",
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
    generated: "Appearance",
    // The appearance page closes its editor, then the page, on Escape.
    ownsEscape: true,
    search: [
      {
        id: "color-scheme",
        targetId: "settings-page-appearance",
        title: msg("Color scheme"),
        searchTerms: [msg("appearance light dark system mode")],
      },
      {
        id: "accent-color",
        title: msg("Accent color"),
        searchTerms: [
          msg("highlight tint buttons links selection red orange yellow green teal blue violet purple magenta pink"),
        ],
      },
      {
        id: "theme",
        targetId: "settings-page-appearance",
        title: msg("Themes"),
        searchTerms: [msg("appearance colors palette custom import")],
      },
      {
        id: "setting-appearance-contrast",
        targetId: "settings-page-appearance",
        title: msg("Contrast"),
        searchTerms: [msg("colors borders interface")],
      },
      {
        id: "setting-glass-opacity",
        targetId: "settings-page-appearance",
        title: msg("Glass opacity"),
        searchTerms: [msg("transparent transparency solid menus dialogs composer")],
      },
      {
        id: "new-session-background",
        title: msg("New session background"),
        searchTerms: [msg("backdrop wallpaper picture empty chat thread dither horizon space")],
      },
      {
        id: "app-icon",
        title: msg("App icon"),
        searchTerms: [msg("dock taskbar logo figure shape color eyes emotion mood face distance size")],
      },
      {
        id: "interface-font",
        title: msg("Interface font"),
        searchTerms: [msg("typography family size system sans")],
      },
      {
        id: "code-font",
        title: msg("Code font"),
        searchTerms: [msg("typography family size monospace code blocks diffs file previews")],
      },
      {
        id: "prompt-font",
        title: msg("Composer font"),
        searchTerms: [msg("prompt font family size")],
      },
      {
        id: "agent-terminal-display",
        title: msg("Agent CLI terminal"),
        searchTerms: [
          msg("terminal palette theme syntax_theme working_animation menu_rows group_tools footer_cost footer_account"),
        ],
      },
      {
        id: "terminal-font",
        title: msg("Terminal font"),
        searchTerms: [msg("terminal font family size")],
      },
      {
        id: "separate-fonts",
        title: msg("Separate fonts"),
        searchTerms: [msg("independent composer terminal typography")],
      },
      {
        id: "font-smoothing",
        title: msg("Font smoothing"),
        searchTerms: [msg("macOS antialiasing")],
      },
      {
        id: "effort-display",
        title: msg("Effort display"),
        searchTerms: [msg("reasoning thinking label bars")],
      },
      {
        id: "math-rendering",
        title: msg("Render math"),
        searchTerms: [msg("latex tex katex equations formulas markdown")],
      },
      {
        id: "word-wrap",
        title: msg("Word wrap"),
        searchTerms: [msg("long lines code blocks diffs file previews")],
      },
      {
        id: "sidebar-row-layout",
        title: msg("Sidebar thread rows"),
        searchTerms: [msg("customize layout items branch environment provider pull request time spacer")],
      },
    ],
  },
  {
    // The device shortcut overrides the generated Enter sends setting until reset.
    id: "chat",
    title: msg("Chat"),
    group: "preferences",
    icon: "message-square-text",
    scope: "device",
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
        title: msg("Show skills in the slash menu"),
        searchTerms: [msg("slash commands skills")],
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
    ],
  },
  { id: "notifications", title: msg("Notifications"), group: "preferences", icon: "bell", generated: "Notifications" },
  {
    id: "voice",
    title: msg("Voice"),
    group: "preferences",
    icon: "mic",
    scope: "device",
    search: [
      {
        id: "voice-input",
        targetId: "settings-page-voice",
        title: msg("Voice input"),
        searchTerms: [msg("dictation microphone speech to text engine")],
      },
      {
        id: "voice-transcription-destination",
        targetId: "settings-page-voice",
        title: msg("Transcribe with"),
        searchTerms: [msg("Voice input")],
      },
      {
        id: "voice-microphones",
        targetId: "settings-page-voice",
        title: msg("Microphone priority"),
        searchTerms: [msg("Test microphone"), msg("Test transcription"), msg("Locate microphones")],
      },
      {
        id: "speech-silence-filtering",
        targetId: "settings-page-voice",
        title: msg("Filter silence"),
        searchTerms: [msg("Install Silero VAD (885 KB)")],
      },
      {
        id: "remove-filler-words",
        targetId: "settings-page-voice",
        title: msg("Remove filler words"),
        searchTerms: [msg("Transcript cleanup")],
      },
      {
        id: "speech-post-processing",
        targetId: "settings-page-voice",
        title: msg("Transcript cleanup"),
        searchTerms: [
          msg("Cleanup model"),
          msg("Cleanup instructions"),
          msg("Correction word"),
          msg("Find local Ollama models"),
          msg("Cleaning transcript…"),
          msg("Skip"),
        ],
      },
      {
        id: "voice-acceleration",
        targetId: "settings-page-voice",
        title: msg("Speech acceleration"),
        searchTerms: [msg("speechAcceleration CPU GPU Whisper")],
      },
      {
        id: "voice-unload",
        targetId: "settings-page-voice",
        title: msg("Unload model"),
        searchTerms: [msg("Unload now"), msg("speechModelUnloadTimeout")],
      },
      {
        id: "voice-streaming",
        targetId: "settings-page-voice",
        title: msg("Streaming transcription"),
        searchTerms: [msg("speechStreaming")],
      },
      {
        id: "voice-raw-audio",
        targetId: "settings-page-voice",
        title: msg("Raw audio"),
        searchTerms: [msg("rawAudio microphone WAV attachment")],
      },
      {
        id: "dictation-shortcut-mode",
        targetId: "settings-page-voice",
        title: msg("Dictation shortcut"),
        searchTerms: [msg("voiceShortcutMode keyboard hotkey auto hold toggle")],
      },
      {
        id: "voice-look",
        targetId: "settings-page-voice",
        title: msg("Recording effect"),
        searchTerms: [msg("voiceLook characters dots animation")],
      },
      {
        id: "speech-dictionary",
        targetId: "settings-page-voice",
        title: msg("Your dictionary"),
        searchTerms: [msg("speechCustomWords spelling aliases")],
      },
      {
        id: "speech-project-dictionary",
        targetId: "settings-page-voice",
        title: msg("Project dictionary"),
        searchTerms: [msg("speechProjectCustomWords spelling aliases")],
      },
      {
        id: "speech-models",
        targetId: "settings-page-voice",
        title: msg("Transcription models"),
        searchTerms: [
          msg("Use existing"),
          msg("Filter by language"),
          msg("Handy Hugging Face GGML"),
          msg("speech voice stt download whisper parakeet canary moonshine accuracy speed benchmark languages"),
        ],
      },
      {
        id: "speech-language",
        targetId: "settings-page-voice",
        title: msg("Transcription language"),
        searchTerms: [msg("speech voice translate english auto detect"), msg("Translate to English")],
      },
      {
        id: "read-aloud",
        title: msg("Read aloud"),
        searchTerms: [
          msg("text to speech speak speed skip code blocks"),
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
    id: "tools",
    title: msg("Tools"),
    group: "agents",
    icon: "plug",
    layout: "fill",
    search: [
      {
        id: "agent-defaults-tools",
        title: msg("Agent permissions"),
        searchTerms: [msg("permission mode reviewer model rules deny ask allow accept edits auto full access")],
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
    ],
  },
  {
    id: "mcp-servers",
    title: msg("MCP servers"),
    group: "agents",
    icon: "cable",
    aliases: ["mcp"],
    search: [
      {
        id: "add-mcp-server",
        targetId: "settings-page-mcp-servers",
        title: msg("Add an MCP server"),
        searchTerms: [msg("model context protocol command arguments http url remove server")],
      },
    ],
  },
  {
    id: "archive",
    title: msg("Archive"),
    group: "agents",
    icon: "archive",
    scope: "device",
  },
  {
    id: "threads",
    title: msg("Threads"),
    group: "agents",
    icon: "messages-square",
    scope: "device",
    search: [
      {
        id: "agent-prune_sessions",
        title: msg("Saved CLI sessions"),
        searchTerms: [msg("prune_sessions delete inactive sessions retention")],
      },
      {
        id: "working-shelf",
        targetId: "settings-page-threads",
        title: msg("Working section"),
        searchTerms: [msg("hide fold running monitoring threads inbox sidebar shelf")],
      },
      {
        id: "auto-settle-inactive-threads",
        targetId: "settings-page-threads",
        title: msg("Auto-settle inactive threads"),
        searchTerms: [msg("sidebar inactivity days no activity automatically")],
      },
      {
        id: "keep-threads-with-pull-requests",
        targetId: "settings-page-threads",
        title: msg("Keep threads with a PR"),
        searchTerms: [msg("pull request inactivity auto-settle merge close sidebar")],
      },
      {
        id: "auto-settle-merged-threads",
        targetId: "settings-page-threads",
        title: msg("Auto-settle merged threads"),
        searchTerms: [msg("pull request merge closed automatically sidebar")],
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
        targetId: "settings-page-threads",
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
        targetId: "settings-page-devices",
        title: msg("Use devices"),
        searchTerms: [msg("device hub simulator emulator ios android install start version")],
      },
      {
        id: "agent-device-access",
        targetId: "settings-page-devices",
        title: msg("Agents can use devices"),
        searchTerms: [msg("allow simulator emulator ios android drive tools sessions")],
      },
      {
        id: "device-sources",
        targetId: "settings-page-devices",
        title: msg("Device sources"),
        searchTerms: [msg("machine over ssh remote mac identity file connection local simulators")],
      },
      {
        id: "device-platform-support",
        targetId: "settings-page-devices",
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
        targetId: "settings-page-scheduled-tasks",
        title: msg("Automations"),
        searchTerms: [msg("schedule cron webhook recurring runs tasks")],
      },
    ],
  },
  { id: "wake", title: msg("Wake"), group: "agents", icon: "alarm-clock", generated: "Wake" },
  {
    id: "projects",
    title: msg("Projects"),
    group: "code",
    icon: "panels-top-left",
    // The scripts are the chat project's own files, whichever scope the other pages edit.
    scope: "device",
    aliases: ["project-scripts", "Project scripts"],
    search: [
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
  { id: "scripts", title: msg("Scripts"), group: "code", icon: "square-terminal", generated: "Scripts" },
  {
    id: "source-control",
    title: msg("Source control"),
    group: "code",
    icon: "git-branch",
    aliases: ["git", "forge"],
    search: [
      {
        id: "source-control-hosts",
        targetId: "settings-page-source-control",
        title: msg("Hosts and accounts"),
        searchTerms: [msg("github gitlab self-hosted git accounts owner repository")],
      },
      {
        id: "pull-request-merge-method",
        targetId: "settings-page-source-control",
        title: msg("Default merge method"),
        searchTerms: [msg("pull request merge squash rebase last selected")],
      },
      {
        id: "issue-trackers",
        targetId: "settings-page-source-control",
        title: msg("Issue trackers"),
        searchTerms: [msg("linear jira issues tracker team api key connect bind project")],
      },
    ],
  },
  {
    id: "worktrees",
    title: msg("Worktree"),
    group: "code",
    icon: "folder-tree",
    generated: "Worktree",
    aliases: ["worktree"],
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
        // The section the linked hosts' own file draws (linked-hosts-settings.tsx), under T3 Code's id.
        id: "linked-environments",
        targetId: "linked-environments",
        title: msg("Linked environments"),
        searchTerms: [msg("link peer another machine vps agents work there handoff pairing code")],
      },
      {
        id: "remote-environments",
        targetId: "settings-page-connections",
        title: msg("Remote environments"),
        searchTerms: [
          msg("ssh remote computers machines host default environment load balancing sharing access"),
          msg("Remote only"),
          msg("Local environment"),
        ],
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
        id: "network-access",
        targetId: "settings-page-access",
        title: msg("Client access"),
        searchTerms: [
          msg("expose backend remote pairing local machine interfaces host restart"),
          msg("network access port address reachable at other devices phone browser"),
        ],
      },
      {
        id: "mcp-url",
        targetId: "mcp-url",
        title: msg("Use Agent in another app (MCP)"),
        searchTerms: [msg("mcp url endpoint outside agent assistant oauth connect app tools events webhook")],
      },
      {
        id: "authorized-clients",
        targetId: "settings-page-access",
        title: msg("Authorized clients"),
        searchTerms: [
          msg(
            "connections server backend local remote access administrative permissions scope pairing links qr code authorized clients sessions revoke endpoint",
          ),
        ],
      },
    ],
  },
  {
    id: "environment",
    title: msg("Environment"),
    group: "connections",
    icon: "variable",
    generated: "Environment",
    aliases: ["env", "secrets"],
  },
  {
    // T3 Code's Maintenance. The app's own section takes this place over and brings its rows
    // (diagnostics-settings.tsx), Doctor's report with it (settings-doctor.tsx): this entry keeps the place.
    id: "diagnostics",
    title: msg("Diagnostics"),
    group: "more",
    icon: "wrench",
    scope: "device",
    aliases: ["maintenance"],
  },
  {
    id: "labs",
    title: msg("Labs"),
    group: "more",
    icon: "flask-conical",
    scope: "device",
    aliases: ["beta"],
    search: [
      {
        id: "agent-rtk",
        title: msg("Command output"),
        searchTerms: [msg("rtk Bash token savings")],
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
        id: "boring-sidebar",
        targetId: "sidebar-labs",
        title: msg("Boring sidebar (group by project)"),
        searchTerms: [msg("beta folders project tree classic sidebar")],
      },
      {
        id: "boring-sidebar-multiline",
        targetId: "sidebar-labs",
        title: msg("Two-line folder rows"),
        searchTerms: [msg("beta boring sidebar folder rows multiline branch pull request details")],
      },
      {
        id: "thread-groups",
        targetId: "sidebar-labs",
        title: msg("Thread groups"),
        searchTerms: [
          msg(
            "beta group related threads sidebar machines add to group move to group organize by topic projects forks subagents",
          ),
        ],
      },
      {
        id: "thread-group-tint",
        targetId: "sidebar-labs",
        title: msg("Group color background"),
        searchTerms: [msg("beta thread group tint colour background highlight sidebar")],
      },
      {
        id: "fast-worktree-checkout",
        title: msg("Fast worktree checkout"),
        searchTerms: [msg("APFS cache copy-on-write Git macOS")],
      },
      {
        id: "proactive-panels",
        title: msg("Open the Subagents panel automatically"),
        searchTerms: [msg("proactive panels timeline agent activity")],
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
        targetId: "settings-page-about",
        title: msg("Version"),
        searchTerms: [msg("about check for updates download install upgrade release")],
      },
      {
        id: "update-track",
        targetId: "settings-page-about",
        title: msg("Update channel"),
        searchTerms: [msg("release channel stable latest nightly prerelease")],
      },
      {
        // The update of the CLI that agent serve runs, which the updates block draws.
        id: "agent-cli-update",
        targetId: "settings-page-about",
        title: msg("Agent CLI"),
        searchTerms: [msg("update cli agent serve upgrade output stop")],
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
];

/** `sections` without those that edit a project alone, unless the chat has one. */
export function availableSections<Section extends SettingsSectionMeta>(
  sections: readonly Section[],
  { project }: { project: boolean },
): readonly Section[] {
  return project ? sections : sections.filter((section) => section.scope !== "project");
}

/** The sections the page has by itself; Devices only while the phone options are on (phones.ts). */
export function builtInSections(chat: { project: boolean; phones?: boolean }): readonly SettingsSectionDefinition[] {
  const sections = availableSections(BUILT_IN, chat);
  return chat.phones ? sections : sections.filter((section) => section.id !== "devices");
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
  return sections.find((section) => section.generated === title);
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
    added.push({ id, title: page.title, group: "preferences", icon: "settings-2", generated: page.title });
  }
  return [...sections, ...added];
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

/**
 * Keys drawn as rows of their own, so their generated rows are left out: the language and the thread details card by
 * General, which keeps them on this device, and the three Background activity keeps, which are saved for this computer
 * and not for a project.
 */
export const REPLACED_FIELDS: readonly string[] = [
  "language",
  "appearance",
  "thread_details",
  "keep_awake",
  "resume_on_start",
  "run_in_background",
];

export function isReplacedField(field: SettingField): boolean {
  return field.path.length === 1 && REPLACED_FIELDS.includes(field.path[0]!);
}

/** The rows of `sections` the search knows. */
export function sectionSearchItems(sections: readonly SettingsSectionMeta[]): SettingsSearchItem[] {
  return sections.flatMap((section) => (section.search ?? []).map((item) => ({ ...item, section: section.id })));
}

/** The rows of the built-in sections. */
export function builtInSearchItems(): SettingsSearchItem[] {
  return sectionSearchItems(BUILT_IN);
}

/** A row for every key of the generated pages, found by its label and by its name in settings.json. */
export function generatedSearchItems(
  view: SettingsView | undefined,
  sections: readonly SettingsSectionMeta[],
): SettingsSearchItem[] {
  return (view?.pages ?? []).flatMap((page) => {
    const section = sectionForGenerated(sections, page.title)?.id ?? slug(page.title);
    return page.fields
      .filter((field) => !isReplacedField(field))
      .map((field) => ({
        id: fieldAnchor(field.path),
        title: field.label,
        section,
        searchTerms: [field.path.join("."), field.path.join(" ")],
      }));
  });
}
