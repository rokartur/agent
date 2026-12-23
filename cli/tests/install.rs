//! Exercise the installer against this build with an isolated home, PATH and release source.
#[cfg(windows)]
mod programs;

#[cfg(any(target_os = "linux", target_os = "macos"))]
#[test]
#[allow(clippy::disallowed_methods)] // This is a separate process test with no attached TUI.
fn dependency_modes_and_failed_downloads() {
    let output = std::process::Command::new("/bin/sh").args(["tests/install.sh", env!("CARGO_BIN_EXE_agent")]).output().unwrap();
    assert!(output.status.success(), "{}\n{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
}

/// `install.ps1` as the README runs it, in both PowerShells, from a server of the test's own in place of GitHub, with
/// stubs for the package managers. The user's PATH in the registry is put back at the end.
#[cfg(windows)]
#[allow(clippy::disallowed_methods)] // As above.
mod windows {
    use std::collections::HashMap;
    use std::io::{BufRead, BufReader, Write};
    use std::net::TcpListener;
    use std::path::{Path, PathBuf};
    use std::process::{Command, Output};
    use std::sync::{Arc, Mutex};

    use super::programs;

    const RELEASE: &str = "https://github.com/rokartur/agent/releases/latest/download";
    const CORE: [&str; 3] = ["Oven-sh.Bun", "BurntSushi.ripgrep.MSVC", "sharkdp.fd"];
    const MEDIA: [&str; 4] = ["ImageMagick.ImageMagick", "oschwartz10612.Poppler", "Gyan.FFmpeg", "yt-dlp.yt-dlp"];

    struct Site {
        base: String,
        files: Arc<Mutex<HashMap<String, Vec<u8>>>>,
    }

    impl Site {
        /// Serves the installer with its release at this server.
        fn new() -> Site {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let base = format!("http://{}", listener.local_addr().unwrap());
            let script = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../site/install.ps1")).unwrap();
            assert!(script.contains(RELEASE));
            let files = Arc::new(Mutex::new(HashMap::from([("/install.ps1".to_string(), script.replace(RELEASE, &format!("{base}/release")).into_bytes())])));
            let served = files.clone();
            std::thread::spawn(move || {
                for stream in listener.incoming() {
                    let mut stream = stream.unwrap();
                    let mut lines = BufReader::new(stream.try_clone().unwrap()).lines().map_while(Result::ok);
                    let Some(path) = lines.next().and_then(|line| line.split(' ').nth(1).map(str::to_string)) else { continue };
                    for _ in lines.take_while(|line| !line.is_empty()) {}
                    let body = served.lock().unwrap().get(&path).cloned();
                    let status = if body.is_some() { "200 OK" } else { "404 Not Found" };
                    let body = body.unwrap_or_default();
                    let _ = write!(stream, "HTTP/1.1 {status}\r\ncontent-type: text/plain\r\ncontent-length: {}\r\nconnection: close\r\n\r\n", body.len());
                    let _ = stream.write_all(&body);
                }
            });
            Site { base, files }
        }

        /// Makes `program` the release's, with its checksum below another system's.
        fn publish(&self, program: &Path) {
            let program = std::fs::read(program).unwrap();
            let sums = format!("{}  agent-linux-x86_64\n{}  agent-windows-x86_64.exe\n", "0".repeat(64), sha256(&program));
            self.put("agent-windows-x86_64.exe", program);
            self.put("SHA256SUMS", sums.into_bytes());
        }

        fn put(&self, name: &str, bytes: Vec<u8>) {
            self.files.lock().unwrap().insert(format!("/release/{name}"), bytes);
        }
    }

    fn sha256(bytes: &[u8]) -> String {
        ring::digest::digest(&ring::digest::SHA256, bytes).as_ref().iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// The user's PATH as the registry holds it, `%VARS%` unexpanded, put back when the test ends.
    struct UserPath(String);

    impl UserPath {
        fn read() -> String {
            let read = "[Console]::Out.Write([Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment').GetValue('Path', '', 'DoNotExpandEnvironmentNames'))";
            let output = Command::new("powershell").args(["-NoProfile", "-Command", read]).output().unwrap();
            assert!(output.status.success(), "{output:?}");
            String::from_utf8(output.stdout).unwrap()
        }

        fn write(value: &str) -> bool {
            let write = "[Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Environment', $true).SetValue('Path', $env:AGENT_TEST_PATH, 'ExpandString')";
            Command::new("powershell").args(["-NoProfile", "-Command", write]).env("AGENT_TEST_PATH", value).status().is_ok_and(|status| status.success())
        }
    }

    impl Drop for UserPath {
        fn drop(&mut self) {
            if !UserPath::write(&self.0) {
                eprintln!("The user's PATH was {}", self.0);
            }
        }
    }

    struct Computer {
        root: PathBuf,
        site: Site,
        shell: &'static str,
    }

    impl Computer {
        fn installed(&self) -> PathBuf {
            self.root.join("local app data").join("Programs").join("agent").join("agent.exe")
        }

        /// Runs the README's line with only `tools` and Windows' own folders on PATH.
        fn install(&self, tools: &Path, deps: Option<&str>) -> Output {
            let system = PathBuf::from(std::env::var_os("SystemRoot").unwrap()).join("System32");
            // Found here: the PATH below may not hold PowerShell 7.
            let shell = std::env::split_paths(&std::env::var_os("PATH").unwrap()).map(|dir| dir.join(format!("{}.exe", self.shell))).find(|file| file.is_file()).unwrap();
            let mut command = Command::new(shell);
            command
                .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &format!("irm {}/install.ps1 | iex", self.site.base)])
                .env("PATH", std::env::join_paths([tools, &system]).unwrap())
                .env("LOCALAPPDATA", self.root.join("local app data"))
                .env_remove("AGENT_INSTALL_DIR")
                .env_remove("AGENT_INSTALL_DEPS");
            if let Some(deps) = deps {
                command.env("AGENT_INSTALL_DEPS", deps);
            }
            command.output().unwrap()
        }

        fn tools(&self, name: &str, programs: &[&str]) -> PathBuf {
            let dir = self.root.join(name);
            programs::install(&dir, programs);
            dir
        }
    }

    fn all(output: &Output) -> String {
        format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr))
    }

    /// Whether PowerShell printed `text`. It wraps a warning at the console's width, so spaces and breaks do not count.
    fn says(output: &Output, text: &str) -> bool {
        let bare = |text: &str| text.split_whitespace().collect::<String>();
        bare(&all(output)).contains(&bare(text))
    }

    #[test]
    #[ignore = "changes the user's PATH while it runs; cli.yml runs it on its throwaway runner"]
    fn the_installer_fills_in_tools_warns_about_a_failed_package_and_stops_on_a_wrong_checksum() {
        let saved = UserPath(UserPath::read());
        let kept = r"%USERPROFILE%\agent-installer-test";
        for shell in ["powershell", "pwsh"] {
            assert!(UserPath::write(kept));
            let root = std::env::temp_dir().join(format!("agent-install-{shell}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            let computer = Computer { root, site: Site::new(), shell };
            let staged = || std::fs::read_dir(computer.installed().parent().unwrap()).unwrap().any(|file| file.unwrap().file_name().to_string_lossy().starts_with(".agent-install-"));
            let done = |output: &Output, version: &str| {
                assert!(output.status.success() && says(output, &format!("Installed {version} to {}", computer.installed().display())), "{shell}: {}", all(output));
                assert!(computer.installed().is_file() && !staged());
            };
            let asked = |tools: &Path| {
                let calls = programs::calls(tools);
                calls.lines().filter(|line| line.starts_with("winget install --exact --id ")).map(|line| line.split(' ').nth(4).unwrap().to_string()).collect::<Vec<_>>()
            };

            // none: only the agent, and its folder joins the user's PATH.
            computer.site.publish(Path::new(env!("CARGO_BIN_EXE_agent")));
            let tools = computer.tools("none", &["winget"]);
            done(&computer.install(&tools, Some("none")), concat!("agent ", env!("CARGO_PKG_VERSION")));
            assert_eq!(programs::calls(&tools), "");
            let path = format!("{kept};{}", computer.installed().parent().unwrap().display());
            assert_eq!(UserPath::read(), path);

            // A release with a small program from here on: Windows PowerShell downloads a large one slowly.
            computer.site.publish(&computer.tools("release", &["agent"]).join("agent.exe"));
            // core: Bun, ripgrep and fd. Git, Bash and grep are absent here and nothing asks for them.
            let tools = computer.tools("core", &["winget"]);
            let output = computer.install(&tools, Some("core"));
            done(&output, "agent stub");
            assert_eq!(asked(&tools), CORE);
            assert!(!all(&output).to_lowercase().contains("git") && !all(&output).contains("WARNING"), "{}", all(&output));
            assert_eq!(UserPath::read(), path, "a second run adds the folder no second time");

            // The default is all; ffprobe alone does not stand for FFmpeg, and a tool already there is left alone.
            let tools = computer.tools("all", &["winget", "rg", "ffprobe"]);
            done(&computer.install(&tools, None), "agent stub");
            assert_eq!(asked(&tools), CORE.iter().chain(&MEDIA).filter(|id| **id != "BurntSushi.ripgrep.MSVC").copied().collect::<Vec<_>>());
            let tools = computer.tools("complete", &["winget", "bun", "rg", "fd", "magick", "pdftotext", "ffmpeg", "ffprobe", "yt-dlp"]);
            done(&computer.install(&tools, Some("all")), "agent stub");
            assert_eq!(programs::calls(&tools), "");

            // Without winget Chocolatey installs them; a package that fails is named, and the rest go on.
            let tools = computer.tools("choco", &["choco"]);
            std::fs::write(tools.join("choco.fails"), "").unwrap();
            let output = computer.install(&tools, Some("all"));
            done(&output, "agent stub");
            let calls = programs::calls(&tools);
            assert_eq!(calls.lines().collect::<Vec<_>>(), ["bun", "ripgrep", "fd", "imagemagick", "poppler", "ffmpeg", "yt-dlp"].map(|name| format!("choco install {name} -y")));
            for id in CORE.iter().chain(&MEDIA) {
                assert!(says(&output, &format!("Could not install {id}. Package manager exited with 1.")), "{id}: {}", all(&output));
            }
            // With neither, the warning says what to install.
            let tools = computer.tools("bare", &[]);
            let output = computer.install(&tools, Some("core"));
            done(&output, "agent stub");
            assert!(says(&output, "Install App Installer (winget) or Chocolatey and rerun this script."), "{}", all(&output));

            // A download that does not match its checksum changes nothing and installs no package.
            let before = std::fs::read(computer.installed()).unwrap();
            computer.site.put("agent-windows-x86_64.exe", b"damaged".to_vec());
            let tools = computer.tools("damaged", &["winget"]);
            let output = computer.install(&tools, None);
            assert!(!output.status.success() && says(&output, "the download does not match its published SHA-256."), "{}", all(&output));
            assert_eq!(programs::calls(&tools), "");
            assert!(std::fs::read(computer.installed()).unwrap() == before, "the working agent stays");
            assert!(!staged());
            let _ = std::fs::remove_dir_all(&computer.root);
        }
        drop(saved);
    }
}
