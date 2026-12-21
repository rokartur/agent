//! Keeps the computer from idle sleep while an agent works: `caffeinate -i` on macOS, `SetThreadExecutionState` on
//! Windows, the inhibit portal on Linux. Dropping the `Hold` lets it sleep again.

#[cfg(target_os = "macos")]
pub struct Hold(std::process::Child);

/// `-w` ends caffeinate with ADE, so a crash leaves no Mac awake.
#[cfg(target_os = "macos")]
pub fn hold() -> Result<Hold, String> {
    use std::process::{Command, Stdio};
    crate::prepare_spawn();
    let child = Command::new("/usr/bin/caffeinate").args(["-i", "-w", &std::process::id().to_string()]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    child.map(Hold).map_err(|error| format!("caffeinate: {error}"))
}

#[cfg(target_os = "macos")]
impl Hold {
    pub fn pid(&self) -> u32 {
        self.0.id()
    }
}

#[cfg(target_os = "macos")]
impl Drop for Hold {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// The hold's thread keeps the state until the sender drops: the state belongs to the thread that set it.
#[cfg(not(target_os = "macos"))]
pub struct Hold {
    _release: async_channel::Sender<()>,
}

#[cfg(windows)]
pub fn hold() -> Result<Hold, String> {
    use windows_sys::Win32::System::Power::{ES_CONTINUOUS, ES_SYSTEM_REQUIRED, SetThreadExecutionState};
    let (release, released) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        // Safe: plain flags; the call only marks this thread's power request.
        unsafe { SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED) };
        let _ = released.recv_blocking();
        unsafe { SetThreadExecutionState(ES_CONTINUOUS) };
    });
    Ok(Hold { _release: release })
}

#[cfg(target_os = "linux")]
pub fn hold() -> Result<Hold, String> {
    use ashpd::desktop::inhibit::{InhibitFlags, InhibitOptions, InhibitProxy};
    let (release, released) = async_channel::bounded::<()>(1);
    std::thread::spawn(move || {
        let held = async_io::block_on(async {
            let proxy = InhibitProxy::new().await?;
            let request = proxy.inhibit(None, InhibitFlags::Suspend.into(), InhibitOptions::default().set_reason("An agent is working")).await?;
            let _ = released.recv().await;
            request.close().await
        });
        if let Err(error) = held {
            eprintln!("ade: the inhibit portal: {error}");
        }
    });
    Ok(Hold { _release: release })
}

#[cfg(test)]
mod tests {
    #[test]
    #[cfg(target_os = "macos")]
    fn caffeinate_runs_until_the_hold_drops() {
        use std::process::{Command, Stdio};
        let alive = |pid: u32| Command::new("kill").args(["-0", &pid.to_string()]).stderr(Stdio::null()).status().unwrap().success();
        let hold = super::hold().unwrap();
        let pid = hold.pid();
        assert!(alive(pid));
        drop(hold);
        assert!(!alive(pid));
    }
}
