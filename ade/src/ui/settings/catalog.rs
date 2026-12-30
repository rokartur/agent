//! The sections of the settings page: their names, groups, order and scope, and the rows the search knows. The five
//! groups, the paths and most search words are T3 Code's (apps/web/src/components/settings/settingsSearch.ts at
//! 3f4e5a218213c8885d9fe10f2c4478829385e5fc, Copyright (c) 2026 T3 Tools Inc., MIT license in
//! ade/web/public/licenses/t3-code-MIT.txt).

use super::sections::Group::{self, *};

pub struct Fixed {
    pub id: &'static str,
    pub title: &'static str,
    pub group: Group,
    pub icon: &'static str,
    pub device: bool,
    pub parent: Option<&'static str>,
    pub after: Option<&'static str>,
    pub aliases: &'static [&'static str],
    pub generated: Option<&'static str>,
    pub fill: bool,
    pub owns_escape: bool,
    pub rows: &'static [FixedRow],
}

pub struct FixedRow {
    pub id: &'static str,
    pub title: &'static str,
    pub terms: &'static [&'static str],
    pub target: Option<&'static str>,
}

const fn section(id: &'static str, title: &'static str, group: Group, icon: &'static str) -> Fixed {
    Fixed { id, title, group, icon, device: false, parent: None, after: None, aliases: &[], generated: None, fill: false, owns_escape: false, rows: &[] }
}

const fn row(id: &'static str, title: &'static str, terms: &'static [&'static str]) -> FixedRow {
    FixedRow { id, title, terms, target: None }
}

impl FixedRow {
    /// The element to show for it, when another view draws the row.
    const fn at(mut self, target: &'static str) -> FixedRow {
        self.target = Some(target);
        self
    }
}

impl Fixed {
    /// Its settings are this device's alone: it shows no scope to pick.
    const fn device(mut self) -> Fixed {
        self.device = true;
        self
    }

    /// A detail page: it has no entry of its own, and its parent's entry is marked while it shows.
    const fn parent(mut self, parent: &'static str) -> Fixed {
        self.parent = Some(parent);
        self
    }

    /// The section it follows in the navigation; the last of its group without one.
    const fn after(mut self, after: &'static str) -> Fixed {
        self.after = Some(after);
        self
    }

    /// Older paths and names that open it.
    const fn aliases(mut self, aliases: &'static [&'static str]) -> Fixed {
        self.aliases = aliases;
        self
    }

    /// The title of the generated page of the host's `SettingsView` whose keys it draws.
    const fn generated(mut self, page: &'static str) -> Fixed {
        self.generated = Some(page);
        self
    }

    /// It has the whole column and scrolls by itself.
    const fn fill(mut self) -> Fixed {
        self.fill = true;
        self
    }

    /// Escape inside it is its own to handle.
    const fn owns_escape(mut self) -> Fixed {
        self.owns_escape = true;
        self
    }

    const fn rows(mut self, rows: &'static [FixedRow]) -> Fixed {
        self.rows = rows;
        self
    }
}

pub const BUILT_IN: &[Fixed] = &[
    section("general", "General", Preferences, "settings-2").generated("General").rows(&[
        row("agent-terminal-alerts", "Agent CLI activity", &["notifications permissions terminal progress_bar OSC PushNotification"]),
        row("agent-shell", "Shell environment", &["shell_snapshot login unix Bash /reload", "Windows command shell pwsh powershell cmd restart", "blood bgrep bfd bdu bjq bawk ripgrep rg fd jq awk"]),
        row("navigation-entries", "Navigation entries", &["hide show sidebar tabs pull requests issues usage", "sidebar links navigation"]),
        row("diff-layout", "Diff layout", &["Stacked or side-by-side lines"]),
        row("diff-color-scheme", "Diff colors", &["Colors for added and removed lines"]),
        row("hide-whitespace-changes", "Hide whitespace changes", &["Ignore whitespace when comparing files."]),
        row("default-diff-file-state", "Collapse files by default", &["Start with file names and expand files as needed."]),
        row("thread-details-items", "Thread details items", &["customize order thread details sidebar tasks usage servers"]),
        row("unpin-confirmation", "Unpin confirmation", &["Confirmations", "ask before thread pinned section"]).at("confirmations"),
        row("archive-confirmation", "Archive confirmation", &["Confirmations", "ask before thread second click inline action"]).at("confirmations"),
        row("delete-confirmation", "Delete confirmation", &["Confirmations", "ask before thread chat history"]).at("confirmations"),
        row("quit-confirmation", "Quit shortcut", &["Confirmations", "close exit hold double press direct keyboard shortcut"]),
        row("terminal-close-confirmation", "Terminal close confirmation", &["Confirmations", "ask before delete stop process shell console history"]),
        row("usage-limits-show-used", "Show usage consumed", &["Display", "usage limits remaining allowance percent bars"]),
        row("language", "Language", &["locale translation english deutsch german español spanish français french português portuguese brasil brazilian chinese 中文 japanese 日本語 korean 한국어 russian русский swedish svenska sprache idioma langue 语言 言語 언어 язык", "polish polski interface language system default"]),
        row("time-format", "Time format", &["timestamp clock locale system browser os 12 hour 24 hour"]),
    ]),
    section("appearance", "Appearance", Preferences, "palette").device().generated("Appearance").owns_escape().rows(&[
        row("color-scheme", "Color scheme", &["appearance light dark system mode"]).at("settings-page-appearance"),
        row("accent-color", "Accent color", &["highlight tint buttons links selection red orange yellow green teal blue violet purple magenta pink"]),
        row("theme", "Themes", &["appearance colors palette custom import"]).at("settings-page-appearance"),
        row("setting-appearance-contrast", "Contrast", &["colors borders interface"]).at("settings-page-appearance"),
        row("setting-glass-opacity", "Glass opacity", &["transparent transparency solid menus dialogs composer"]).at("settings-page-appearance"),
        row("new-session-background", "New session background", &["backdrop wallpaper picture empty chat thread dither horizon space"]),
        row("app-icon", "App icon", &["dock taskbar logo figure shape color eyes emotion mood face distance size"]),
        row("interface-font", "Interface font", &["typography family size system sans"]),
        row("code-font", "Code font", &["typography family size monospace code blocks diffs file previews"]),
        row("prompt-font", "Composer font", &["prompt font family size"]),
        row("agent-terminal-display", "Agent CLI terminal", &["terminal palette theme syntax_theme working_animation menu_rows group_tools footer_cost footer_account"]),
        row("terminal-font", "Terminal font", &["terminal font family size"]),
        row("separate-fonts", "Separate fonts", &["independent composer terminal typography"]),
        row("font-smoothing", "Font smoothing", &["macOS antialiasing"]),
        row("effort-display", "Effort display", &["reasoning thinking label bars"]),
        row("math-rendering", "Render math", &["latex tex katex equations formulas markdown"]),
        row("word-wrap", "Word wrap", &["long lines code blocks diffs file previews"]),
        row("sidebar-row-layout", "Sidebar thread rows", &["customize layout items branch environment provider pull request time spacer"]),
    ]),
    section("chat", "Chat", Preferences, "message-square-text").device().rows(&[
        row("agent-defaults-chat", "Reasoning effort", &["thinking model high low medium minimal max"]),
        row("agent-subagents", "Agent subagents", &["subagents concurrency implementation_effort max_running max_sessions model children StartSession"]),
        row("agent-compaction", "Context management", &["auto_compact precompute_compaction reserve_tokens condense.enabled automatic compaction background summaries reserved tokens old tool results"]),
        row("agent-style", "Response style", &["ponytail caveman ultracave megacave output_style Claude Code concise"]),
        row("show-skills-in-slash-menu", "Show skills in the slash menu", &["slash commands skills"]),
        row("composer-rich-text", "Rich text composer", &["live markdown formatting editor"]),
        row("resize-image-attachments", "Resize image attachments", &["photos pictures scale 2000 pixels"]),
        row("send-shortcut", "Send shortcut", &["enter multiline prompt new line composer"]),
        row("follow-up-behavior", "Follow-up behavior", &["steer queue alternate message running turn"]),
        row("side-thread-open-target", "Open subagents and side chats in", &["subagent side chat linked thread click right panel side panel main view command ctrl middle click"]),
        row("file-link-open-target", "Open file links in", &["click file path chip preview dialog popup modal right panel side panel"]),
        row("open-threads-at-last-user-message", "Open threads at your last message", &["scroll position anchor jump bottom end last message reply start reading"]),
    ]),
    section("notifications", "Notifications", Preferences, "bell").generated("Notifications"),
    section("voice", "Voice", Preferences, "mic").device().rows(&[
        row("voice-input", "Voice input", &["dictation microphone speech to text engine"]).at("settings-page-voice"),
        row("voice-transcription-destination", "Transcribe with", &["Voice input"]).at("settings-page-voice"),
        row("voice-microphones", "Microphone priority", &["Test microphone", "Test transcription", "Locate microphones"]).at("settings-page-voice"),
        row("speech-silence-filtering", "Filter silence", &["Install Silero VAD (885 KB)"]).at("settings-page-voice"),
        row("remove-filler-words", "Remove filler words", &["Transcript cleanup"]).at("settings-page-voice"),
        row("speech-post-processing", "Transcript cleanup", &["Cleanup model", "Cleanup instructions", "Correction word", "Find local Ollama models", "Cleaning transcript…", "Skip"]).at("settings-page-voice"),
        row("voice-acceleration", "Speech acceleration", &["speechAcceleration CPU GPU Whisper"]).at("settings-page-voice"),
        row("voice-unload", "Unload model", &["Unload now", "speechModelUnloadTimeout"]).at("settings-page-voice"),
        row("voice-streaming", "Streaming transcription", &["speechStreaming"]).at("settings-page-voice"),
        row("voice-raw-audio", "Raw audio", &["rawAudio microphone WAV attachment"]).at("settings-page-voice"),
        row("dictation-shortcut-mode", "Dictation shortcut", &["voiceShortcutMode keyboard hotkey auto hold toggle"]).at("settings-page-voice"),
        row("voice-look", "Recording effect", &["voiceLook characters dots animation"]).at("settings-page-voice"),
        row("speech-dictionary", "Your dictionary", &["speechCustomWords spelling aliases"]).at("settings-page-voice"),
        row("speech-project-dictionary", "Project dictionary", &["speechProjectCustomWords spelling aliases"]).at("settings-page-voice"),
        row("speech-models", "Transcription models", &["Use existing", "Filter by language", "Handy Hugging Face GGML", "speech voice stt download whisper parakeet canary moonshine accuracy speed benchmark languages"]).at("settings-page-voice"),
        row("speech-language", "Transcription language", &["speech voice translate english auto detect", "Translate to English"]).at("settings-page-voice"),
        row("read-aloud", "Read aloud", &["text to speech speak speed skip code blocks", "System voice", "Word timing", "Local voices", "Grok TTS OpenRouter ElevenLabs Kokoro Qwen3-TTS Piper Kitten TTS Pocket TTS"]),
    ]),
    section("providers", "Providers", Agents, "bot").device().rows(&[
        row("usage-providers", "Usage providers", &["CLIProxyAPI", "Add hub", "Management key", "HTTP quota"]),
        row("agent-providers", "Agent providers", &["agents cli install sign in subscription api key models usage limit fallback"]).at("settings-page-providers"),
        row("agent-account-rules", "Accounts and limits", &["accounts start_on switch_at_percent threshold soonest reset least used usage limit"]),
        row("agent-accounts", "Agent account limits", &["accounts fallback_model when_all_over_limit default provider least-used block"]),
        row("agent-headroom_env", "Headroom service", &["headroom_env HEADROOM_TOOL_SEARCH service environment"]),
        row("agent-custom-providers", "Custom CLI providers", &["custom_providers endpoint model api_key_env base_url responses messages chat completions"]),
        row("agent-defaults-providers", "Models and generation", &["default small image model speed fast ultrafast message threads prompt cache lifetime"]),
        row("agent-preferences", "Agent preferences", &["provider order sort models web search context windows headroom proxy url token"]).at("settings-page-providers"),
    ]),
    section("bots", "Bots", Agents, "users").device().rows(&[
        row("bots", "Bots", &["captains team inbox calendar active work grok import read-only"]),
    ]),
    section("tools", "Tools", Agents, "plug").fill().rows(&[
        row("agent-defaults-tools", "Agent permissions", &["permission mode reviewer model rules deny ask allow accept edits auto full access"]),
        row("agent-search", "Web search", &["web_search_max_uses paid Anthropic searches per request"]),
        row("agent-memory", "Instructions and memory", &["memory_mode context_source instruction_excludes claudeMdExcludes glob imports MEMORY.md CLAUDE.md .agents .claude"]),
        row("tools-lsp", "Language servers", &["lsp diagnostics compiler root markers extensions"]),
        row("tools-hooks", "Startup commands", &["on_start hooks script shell command"]),
        row("tool-permissions", "Skills and plugins", &["tools skills plugins permissions approve allow mcp servers agent files codex html project"]).at("settings-page-tools"),
    ]),
    section("mcp-servers", "MCP servers", Agents, "cable").aliases(&["mcp"]).rows(&[
        row("add-mcp-server", "Add an MCP server", &["model context protocol command arguments http url remove server"]).at("settings-page-mcp-servers"),
    ]),
    section("archive", "Archive", Agents, "archive").device(),
    section("threads", "Threads", Agents, "messages-square").device().rows(&[
        row("agent-prune_sessions", "Saved CLI sessions", &["prune_sessions delete inactive sessions retention"]),
        row("working-shelf", "Working section", &["hide fold running monitoring threads inbox sidebar shelf"]).at("settings-page-threads"),
        row("auto-settle-inactive-threads", "Auto-settle inactive threads", &["sidebar inactivity days no activity automatically"]).at("settings-page-threads"),
        row("keep-threads-with-pull-requests", "Keep threads with a PR", &["pull request inactivity auto-settle merge close sidebar"]).at("settings-page-threads"),
        row("auto-settle-merged-threads", "Auto-settle merged threads", &["pull request merge closed automatically sidebar"]).at("settings-page-threads"),
        row("snooze-limited-threads", "Snooze until limits reset", &["snoozeLimitedThreads usage limits reset"]),
        row("auto-resume-limited-threads", "Resume after usage limits", &["autoResumeLimitedThreads retry usage limits reset"]),
        row("snooze-options", "Snooze options", &["snooze presets times later tonight tomorrow next week remind"]).at("settings-page-threads"),
        row("response-streaming", "Response streaming", &["output token paragraph buffered wait turn legacy", "live streaming text as it arrives"]),
    ]),
    section("devices", "Devices", Agents, "smartphone").device().rows(&[
        row("device-hub", "Use devices", &["device hub simulator emulator ios android install start version"]).at("settings-page-devices"),
        row("agent-device-access", "Agents can use devices", &["allow simulator emulator ios android drive tools sessions"]).at("settings-page-devices"),
        row("device-sources", "Device sources", &["machine over ssh remote mac identity file connection local simulators"]).at("settings-page-devices"),
        row("device-platform-support", "Local simulators", &["simulator support xcode android studio sdk avd runtime"]).at("settings-page-devices"),
    ]),
    section("scheduled-tasks", "Scheduled tasks", Agents, "calendar-clock").aliases(&["automations", "tasks"]).rows(&[
        row("automations", "Automations", &["schedule cron webhook recurring runs tasks"]).at("settings-page-scheduled-tasks"),
    ]),
    section("wake", "Wake", Agents, "alarm-clock").generated("Wake"),
    section("projects", "Projects", Code, "panels-top-left").device().aliases(&["project-scripts", "Project scripts"]).rows(&[
        row("import-projects", "Import projects and their threads", &["welcome page import existing threads agents"]),
        row("project-scripts", "Project scripts", &["project actions setup script run script commands"]),
    ]),
    section("scripts", "Scripts", Code, "square-terminal").generated("Scripts"),
    section("source-control", "Source control", Code, "git-branch").aliases(&["git", "forge"]).rows(&[
        row("source-control-hosts", "Hosts and accounts", &["github gitlab self-hosted git accounts owner repository"]).at("settings-page-source-control"),
        row("pull-request-merge-method", "Default merge method", &["pull request merge squash rebase last selected"]).at("settings-page-source-control"),
        row("issue-trackers", "Issue trackers", &["linear jira issues tracker team api key connect bind project"]).at("settings-page-source-control"),
    ]),
    section("worktrees", "Worktree", Code, "folder-tree").aliases(&["worktree"]).generated("Worktree"),
    section("connections", "Environments", Connections, "server").device().aliases(&["environments"]).rows(&[
        row("linked-environments", "Linked environments", &["link peer another machine vps agents work there handoff pairing code"]).at("linked-environments"),
        row("remote-environments", "Remote environments", &["ssh remote computers machines host default environment load balancing sharing access", "Remote only", "Local environment"]).at("settings-page-connections"),
    ]),
    section("access", "Sharing & access", Connections, "shield-check").device().aliases(&["client-access", "Client access", "clients"]).rows(&[
        row("network-access", "Client access", &["expose backend remote pairing local machine interfaces host restart", "network access port address reachable at other devices phone browser"]).at("settings-page-access"),
        row("mcp-url", "Use Agent in another app (MCP)", &["mcp url endpoint outside agent assistant oauth connect app tools events webhook"]).at("mcp-url"),
        row("authorized-clients", "Authorized clients", &["connections server backend local remote access administrative permissions scope pairing links qr code authorized clients sessions revoke endpoint"]).at("settings-page-access"),
    ]),
    section("environment", "Environment", Connections, "variable").aliases(&["env", "secrets"]).generated("Environment"),
    section("diagnostics", "Diagnostics", More, "wrench").device().aliases(&["maintenance"]),
    section("labs", "Labs", More, "flask-conical").device().aliases(&["beta"]).rows(&[
        row("agent-rtk", "Command output", &["rtk Bash token savings"]),
        row("workflows-beta", "Workflows", &["beta workflow durable runs automation steps schedule webhook folder"]).at("workflows"),
        row("workflow-skipped-runs", "Skipped runs kept", &["workflow history retention delete old skipped runs webhook"]).at("workflows"),
        row("boring-sidebar", "Boring sidebar (group by project)", &["beta folders project tree classic sidebar"]).at("sidebar-labs"),
        row("boring-sidebar-multiline", "Two-line folder rows", &["beta boring sidebar folder rows multiline branch pull request details"]).at("sidebar-labs"),
        row("thread-groups", "Thread groups", &["beta group related threads sidebar machines add to group move to group organize by topic projects forks subagents"]).at("sidebar-labs"),
        row("thread-group-tint", "Group color background", &["beta thread group tint colour background highlight sidebar"]).at("sidebar-labs"),
        row("fast-worktree-checkout", "Fast worktree checkout", &["APFS cache copy-on-write Git macOS"]),
        row("proactive-panels", "Open the Subagents panel automatically", &["proactive panels timeline agent activity"]),
        row("broadcast-mode", "Broadcast mode", &["streaming screen sharing privacy secrets"]),
        row("thread-popout-windows", "Thread pop-out windows", &["beta popout pop out detach floating standalone thread window"]),
    ]),
    section("about", "About", More, "info").device().rows(&[
        row("app-version", "Version", &["about check for updates download install upgrade release"]).at("settings-page-about"),
        row("update-track", "Update channel", &["release channel stable latest nightly prerelease"]).at("settings-page-about"),
        row("agent-cli-update", "Agent CLI", &["update cli agent serve upgrade output stop"]).at("settings-page-about"),
        row("cli-command", "CLI command", &["cli terminal shell path install command line"]),
        row("welcome-page", "Welcome page", &["onboarding setup first run getting started agents import projects"]),
        row("open-source-licenses", "Open source licenses", &["Legal", "Third-party notices"]),
    ]),
    section("open-source-licenses", "Open source licenses", More, "scale").device().parent("about").aliases(&["licenses"]),
];

/// The sections the web handed to the page: one of a known id takes that one's place.
pub const OWN: &[Fixed] = &[
    section("diagnostics", "Diagnostics", More, "wrench").device().aliases(&["maintenance"]).rows(&[
        row("agent-feedback", "Agent feedback", &["report bug problem agent team send feedback agents tools automatic when i ask"]),
        row(
            "view-diagnostics",
            "Diagnostics",
            &[
                "logs traces processes resource history failures spans cpu memory",
                "Live Processes",
                "Latest Failures",
                "Most Common Failures",
                "Slowest Spans",
                "Top Span Names",
                "Resource monitor",
                "Host & collection",
                "Resource timeline",
                "Live process tree",
                "Instrumented application I/O",
            ],
        ),
        row("triage", "Triage", &["log version policy troubleshooting support"]),
        row("doctor-database", "Database", &["doctor store index sessions transcripts copies storage disk size check"]),
        row("doctor-repairs", "Repairs", &["doctor repair fix reclaim index space restrict permissions restore sessions delete copies"]),
        row("doctor-accounts", "Accounts", &["doctor check accounts providers login agent cli"]),
    ]),
    section("diagnostics-details", "Processes and traces", More, "activity").device().parent("diagnostics").fill().rows(&[row(
        "telemetry-export",
        "OpenTelemetry export",
        &["OTel OTLP telemetry export endpoints logs traces metrics Grafana"],
    )]),
    section("background", "Background activity", More, "activity").device().after("diagnostics").rows(&[
        row(
            "background-activity",
            "Background activity",
            &["balanced performance battery saver advanced git fetch provider health refresh host power monitor idle policy", "custom profile pause locked low power battery interval"],
        ),
        row("git-fetch-interval", "Git fetch interval", &["automatic remote branch refresh background credentials security keys seconds off"]).at("background-activity"),
        row("keep-awake-while-agents-work", "Keep awake while agents work", &["caffeinate sleep prevent stay awake power laptop lid inhibit"]),
        row("continue-threads-after-server-update", "Continue threads after restarts", &["resume running active interrupted work restart reboot machine crash desktop update automatically"]),
        row("keep-working-without-the-window", "Keep working after the window closes", &["background hide close window bots routines scheduled tasks tray"]),
        row("start-agent-at-login", "Start Agent at login", &["autostart launch startup boot login item background"]),
    ]),
    section("keybindings", "Keybindings", Preferences, "keyboard")
        .device()
        .after("notifications")
        .aliases(&["shortcuts", "Shortcuts", "keyboard-shortcuts", "Keyboard shortcuts", "keys"])
        .rows(&[row("keybindings", "Keybindings", &["keyboard shortcuts hotkeys commands bindings json"])]),
    section("browser", "Browser", Agents, "globe").after("threads").generated("Browser").rows(&[
        row("browser-profiles", "Browser profiles", &["Browsing"]),
        row("browser-floating-preview", "Floating browser preview", &["Picture-in-Picture agent pages"]),
        row("browser-recording", "Tab recording", &["Frames per second", "Clicks", "Browser shortcuts", "Cursor"]),
        row("browser-open-links", "Open links in", &["terminal system built-in"]),
        row("browser-default-profile", "Default browser profile", &[]).at("browser-profiles"),
        row("browser-search-engine", "Search engine", &["address bar duckduckgo google bing brave kagi ecosia custom url"]),
        row("browser-default-viewport", "Default browser viewport", &["preview size width height device desktop mobile rotate"]),
        row("browser-default-zoom", "Default browser zoom", &["preview page scale tabs percent"]),
        row("browser-default-appearance", "Default browser appearance", &["preview color scheme light dark system os"]),
    ]),
];

pub const SNAPSHOTS: Fixed = section("snap-shot", "SnapShots", Preferences, "camera").device().after("voice").rows(&[
    row("snap-shot-enabled", "Enable SnapShots", &["snapShotEnabled"]),
    row("snap-shot-shortcut", "Snapshot shortcut", &["snapShotShortcut"]),
    row("snap-shot-mac-access", "macOS permissions", &["Screen Recording", "Accessibility", "Microphone", "Full Disk Access"]),
    row("snap-shot-accessibility", "Include accessibility text", &["snapShotIncludeAccessibility"]),
    row("snap-shot-sound", "Snapshot sound", &["snapShotPlaySound snapShotSound soft-pop camera-shutter"]),
    row("snap-shot-flash", "Flash captured window", &["snapShotFlash"]),
    row("snap-shot-animations", "Animate snapshots", &["snapShotAnimations"]),
]);

pub const SECRETS: Fixed = section("secrets", "Secrets", Agents, "key-round")
    .device()
    .after("providers")
    .rows(&[row("secret-providers", "Secret providers", &["1Password", "op://", "Service Account", "Connect"]), row("secret-providers-add", "Add secret provider", &["1Password CLI"])]);
