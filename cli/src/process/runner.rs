use std::process::Command;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shell {
    Bash,
    Pwsh,
    WindowsPs51,
    Cmd,
}

impl Shell {
    pub fn active() -> Self {
        #[cfg(windows)]
        {
            static ACTIVE: std::sync::OnceLock<Shell> = std::sync::OnceLock::new();
            *ACTIVE.get_or_init(|| {
                let setting = crate::home().and_then(|home| crate::settings::load(&home)).map(|s| s.shell).unwrap_or_default();
                Self::select(&setting, |shell| super::executable(shell).is_ok())
            })
        }
        #[cfg(unix)]
        Self::select("bash", |_| true)
    }

    fn select(setting: &str, found: impl Fn(Self) -> bool) -> Self {
        match setting {
            "bash" => Self::Bash,
            "pwsh" => Self::Pwsh,
            "powershell" => Self::WindowsPs51,
            "cmd" => Self::Cmd,
            _ if found(Self::Bash) => Self::Bash,
            _ if found(Self::Pwsh) => Self::Pwsh,
            _ => Self::WindowsPs51,
        }
    }

    pub fn tool(self) -> &'static str {
        match self {
            Self::Bash => "Bash",
            Self::Pwsh | Self::WindowsPs51 => "PowerShell",
            Self::Cmd => "Cmd",
        }
    }

    /// The name the model knows `tool` by. The shell tool is `Bash` everywhere inside: in saved sessions, events, hooks and plugins.
    pub fn offered(self, tool: &str) -> &str {
        if tool == Self::Bash.tool() { self.tool() } else { tool }
    }

    /// The inside name of the tool the model calls `offered`.
    pub fn own(self, offered: &str) -> &str {
        if offered == self.tool() { Self::Bash.tool() } else { offered }
    }

    /// The agent's own `text` about its Bash tool, under the name the model sees.
    pub fn named(self, text: &str) -> String {
        text.replace(Self::Bash.tool(), self.tool())
    }

    pub fn prompt(self) -> &'static str {
        match self {
            Self::Bash => "$ ",
            Self::Pwsh | Self::WindowsPs51 => "PS> ",
            Self::Cmd => "> ",
        }
    }

    pub fn instructions(self) -> &'static str {
        match self {
            Self::Bash => "Use Bash syntax.",
            Self::Pwsh => "Use PowerShell 7 (pwsh) syntax, e.g. Get-ChildItem and $env:PATH.",
            Self::WindowsPs51 => "Use Windows PowerShell 5.1 syntax, e.g. Get-ChildItem and $env:PATH. Use separate calls or if ($?) { ... } instead of && or ||.",
            Self::Cmd => "Use cmd.exe syntax, e.g. dir and %PATH%.",
        }
    }

    pub fn command(self, script: &str, background: bool) -> Result<Command, String> {
        if self == Self::Bash {
            let mut command = super::tool_command(super::shell(if background { "sh" } else { "bash" })?);
            command.args(["-c", script]);
            return Ok(command);
        }
        #[cfg(unix)]
        {
            Err("Native Windows shells are available on Windows.".into())
        }
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            // Blood's shims are sh scripts, which PowerShell and cmd do not run.
            let mut command = super::with_tools(super::command(super::executable(self)?), false);
            if self == Self::Cmd {
                // /s strips the outer pair. Leave inner quotes and operators for cmd itself.
                command.args(["/d", "/s", "/c"]).raw_arg(format!(r#""chcp 65001 >nul & {script}""#));
            } else {
                command
                    .args(["-NoLogo", "-NoProfile", "-NonInteractive", "-Command"])
                    .arg(format!("[Console]::OutputEncoding=$OutputEncoding=[Text.UTF8Encoding]::new($false)\n{script}\nif (!$?) {{ if ($LASTEXITCODE) {{ exit $LASTEXITCODE }}; exit 1 }}"));
            }
            Ok(command)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn auto_prefers_git_then_pwsh_then_inbox_powershell() {
        assert_eq!(Shell::select("auto", |_| true), Shell::Bash);
        assert_eq!(Shell::select("auto", |s| s != Shell::Bash), Shell::Pwsh);
        assert_eq!(Shell::select("auto", |_| false), Shell::WindowsPs51);
        for (setting, shell) in [("cmd", Shell::Cmd), ("powershell", Shell::WindowsPs51), ("pwsh", Shell::Pwsh), ("bash", Shell::Bash)] {
            assert_eq!(Shell::select(setting, |_| false), shell);
        }
    }

    #[test]
    fn a_tool_name_round_trips_through_the_active_shells_name() {
        for (shell, name) in [(Shell::Bash, "Bash"), (Shell::Pwsh, "PowerShell"), (Shell::WindowsPs51, "PowerShell"), (Shell::Cmd, "Cmd")] {
            assert_eq!((shell.offered("Bash"), shell.own(name), shell.own("Bash")), (name, "Bash", "Bash"));
            assert_eq!((shell.offered("Read"), shell.own("Read")), ("Read", "Read"));
        }
        // Another shell's name stays unknown.
        assert_eq!(Shell::Cmd.own("PowerShell"), "PowerShell");
        assert_eq!(Shell::Bash.own("Cmd"), "Cmd");
        assert_eq!(Shell::Pwsh.named("a Bash task"), "a PowerShell task");
    }
}
