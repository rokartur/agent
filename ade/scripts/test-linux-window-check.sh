#!/usr/bin/env bash
# Format, lint and unit-test ade/tauri/src/linux_window/ in a scratch crate, in the same unprivileged container the other
# test-linux-window stages use (plans/ade-t3-evidence/linux.md), on the machine whose Docker engine it talks to (the Mac Studio,
# context kiri). A scratch crate, because the module is small and the app's own test build downloads CEF: the module's four files
# (policy.rs, focus.rs, idle.rs and a mod.rs without its tauri half) are copied into a bin crate with the dependencies the
# contract names, so dead code shows as it does in the app, and the Cargo.lock of the app pins the same versions. The real
# mod.rs is type-checked by the app's own build (ade-t3-6517-linux.sh, build and checks phases).
#
# Usage: test-linux-window-check.sh <module dir> <crate dir>
#   <module dir>  ade/tauri/src/linux_window (read only)       <crate dir>  where the scratch crate is made (replaced)
# Environment:
#   ADE_LW_HOME     the container's home, with the Rust toolchain of the build in .cargo and .rustup               (required)
#   ADE_LW_LOCK     a Cargo.lock to start from, normally ade/Cargo.lock, so the versions are the app's              (optional)
#   ADE_LW_RUSTFMT  the rustfmt.toml of ade/                                                                       (optional)
#   ADE_LW_NAME (lw)  ADE_LW_IMAGE (ade-t3-6517-linux-win-tools:arm64)  ADE_LW_SECCOMP  ADE_LW_PLATFORM  ADE_LW_CPUS (2)
#   ADE_LW_MEM (8g)   ADE_LW_STEPS  what to run, default "fmt clippy test" (a subset, in order); fmt-write formats the scratch
#                     crate's copies in place, to be copied back by hand
set -euo pipefail
export PATH="/opt/homebrew/bin:/usr/local/bin:$PATH"
module=${1:?module dir}
crate=${2:?crate dir}
home=${ADE_LW_HOME:?ADE_LW_HOME: the container home with .cargo and .rustup}
name=ade-t3-6517-linux-${ADE_LW_NAME:-lw}-check-$$
image=${ADE_LW_IMAGE:-ade-t3-6517-linux-win-tools:arm64}
seccomp=${ADE_LW_SECCOMP:-$PWD/seccomp-userns-v2.json}
platform=${ADE_LW_PLATFORM:-linux/arm64}
cpus=${ADE_LW_CPUS:-2}
mem=${ADE_LW_MEM:-8g}
steps=${ADE_LW_STEPS:-fmt clippy test}
d() { docker --context kiri "$@"; }
for f in policy focus idle mod; do [ -s "$module/$f.rs" ] || { echo "no $module/$f.rs" >&2; exit 2; }; done
[ -d "$home/.cargo" ] || { echo "no $home/.cargo: build the app once first (ade-t3-6517-linux.sh build)" >&2; exit 2; }

rm -rf "$crate" && mkdir -p "$crate/src/linux_window"
cp "$module/policy.rs" "$module/focus.rs" "$module/idle.rs" "$crate/src/linux_window/"
[ -n "${ADE_LW_LOCK:-}" ] && cp "$ADE_LW_LOCK" "$crate/Cargo.lock"
[ -n "${ADE_LW_RUSTFMT:-}" ] && cp "$ADE_LW_RUSTFMT" "$crate/rustfmt.toml"
cat >"$crate/Cargo.toml" <<'TOML'
[package]
name = "lw-check"
version = "0.0.0"
edition = "2024"
publish = false

# The dependencies the module adds to ade-tauri (target_os = "linux"); all four are in the app's Cargo.lock already.
[dependencies]
glib-sys = "0.22"
libc = "0.2"
raw-window-handle = "0.6"
x11rb = { version = "0.14", default-features = false, features = ["xinput"] }
TOML
# mod.rs without the part that needs tauri: the two public functions are replaced by ones with the same bodies' calls.
python3 - "$module/mod.rs" "$crate/src/linux_window/mod.rs" <<'PY'
import re, sys
text = open(sys.argv[1]).read()
text = re.sub(r"use tauri::\{[^}]*\};\n", "", text)
stub = '''/// Stands for the app's `start` and `on_window_event`: the same calls, a window that has no handle.
pub fn start() {
    #[cfg(target_os = "linux")]
    {
        if runs("idle") {
            eprintln!("stopped {}", idle::quiet_main_loop());
        }
        if runs("focus") {
            if let Some(parent) = xid(&NoWindow) {
                focus::wait_for_host(parent).unwrap();
            }
            watch("main".to_string(), NoWindow);
        }
    }
}

pub fn on_window_event(label: &str, destroyed: bool) {
    #[cfg(target_os = "linux")]
    if runs("focus") {
        if destroyed {
            forget(label);
        } else if !is_watched(label) {
            watch(label.to_string(), NoWindow);
        }
    }
}

#[cfg(target_os = "linux")]
struct NoWindow;

#[cfg(target_os = "linux")]
impl raw_window_handle::HasWindowHandle for NoWindow {
    fn window_handle(&self) -> Result<raw_window_handle::WindowHandle<'_>, raw_window_handle::HandleError> {
        Err(raw_window_handle::HandleError::Unavailable)
    }
}

'''
text, n = re.subn(r"/// Starts what a Linux window needs.*?(?=/// Whether the fix called)", lambda _: stub, text, flags=re.S)
if n != 1:
    sys.exit("mod.rs: the two public functions were not found")
open(sys.argv[2], "w").write(re.sub(r"\n{3,}", "\n\n", text))
PY
cat >"$crate/src/main.rs" <<'RS'
mod linux_window;

fn main() {
    linux_window::start();
    linux_window::on_window_event("main", false);
    linux_window::on_window_event("main", true);
}
RS

d rm -f "$name" >/dev/null 2>&1 || true
trap 'd rm -f "$name" >/dev/null 2>&1 || true' EXIT
inner='set -uo pipefail
export PATH=$HOME/.cargo/bin:$PATH CARGO_TERM_COLOR=never CARGO_INCREMENTAL=0 CARGO_PROFILE_DEV_DEBUG=0 CARGO_BUILD_JOBS='"$cpus"'
cd /work/check && rustc -V && cargo -V
rc=0
for step in $STEPS; do
  echo "== $step"
  case $step in
    fmt) cargo fmt --check && rustfmt --check --edition 2024 --config-path /work/check/rustfmt.toml /work/module/mod.rs ;;
    fmt-write) cargo fmt ;;
    clippy) cargo clippy --all-targets -- -D warnings ;;
    test) xvfb-run -a -s "-screen 0 1280x800x24" cargo test -- --test-threads=1 --nocapture ;;
    *) echo "unknown step $step"; false ;;
  esac
  s=$?; echo "== $step exit $s"; [ $s -eq 0 ] || rc=1
done
exit $rc'
set +e
d run --init --name "$name" --platform "$platform" --network bridge --user ubuntu \
  --cpus "$cpus" --memory "$mem" --memory-swap "$mem" --pids-limit 4096 --shm-size 1g \
  --cap-drop ALL --security-opt no-new-privileges --security-opt "seccomp=$seccomp" \
  -e HOME=/home/ubuntu -e "STEPS=$steps" \
  -v "$home:/home/ubuntu" -v "$crate:/work/check" -v "$module:/work/module:ro" \
  "$image" bash -c "$inner"
rc=$?
echo "check exit $rc"
exit "$rc"
