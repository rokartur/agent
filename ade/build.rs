fn main() {
    // The Iconly icons come from a private submodule; a checkout without it builds with the kit's Lucide icons.
    println!("cargo:rustc-check-cfg=cfg(iconly)");
    println!("cargo:rerun-if-changed=assets/iconly");
    if std::path::Path::new("assets/iconly/Light").is_dir() {
        println!("cargo:rustc-cfg=iconly");
    }
    // macOS reads why an app uses the microphone and speech recognition from its Info.plist; until M8 bundles the app,
    // the bare binary carries the plist in its __TEXT,__info_plist section.
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos") {
        println!("cargo:rerun-if-changed=Info.plist");
        println!("cargo:rustc-link-arg-bins=-Wl,-sectcreate,__TEXT,__info_plist,{}/Info.plist", env!("CARGO_MANIFEST_DIR"));
        dock_icon();
    }
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        println!("cargo:rerun-if-changed=ade.exe.manifest");
        println!("cargo:rustc-link-arg-bins=/MANIFEST:EMBED");
        println!("cargo:rustc-link-arg-bins=/MANIFESTINPUT:{}/ade.exe.manifest", env!("CARGO_MANIFEST_DIR"));
    }
    syntaxes();
}

/// The syntaxes the diff and the editor highlight: 0.47 MB of binary against 1.12 MB for bat's whole set (plans/ade.md,
/// "The parts added to the window").
const SYNTAXES: [&str; 32] = [
    "Plain Text",
    "Rust",
    "TypeScript",
    "TypeScriptReact",
    "JavaScript",
    "JSON",
    "TOML",
    "YAML",
    "Markdown",
    "HTML",
    "CSS",
    "SCSS",
    "Bourne Again Shell (bash)",
    "Shell-Unix-Generic",
    "commands-builtin-shell-bash",
    "Python",
    "Go",
    "C",
    "C++",
    "Swift",
    "Java",
    "Kotlin",
    "Ruby",
    "SQL",
    "Diff",
    "Makefile",
    "Dockerfile",
    "Lua",
    "Zig",
    "XML",
    "Git Commit",
    "Git Common",
];

/// Writes `syntaxes.packdump` to OUT_DIR: bat's set from `two-face` with every syntax outside `SYNTAXES` emptied.
/// Emptied, not removed: the set is already linked, so a syntax keeps its place and each context its name for the
/// references between syntaxes (Markdown's code fences) to stay valid.
fn syntaxes() {
    let out = std::path::Path::new(&std::env::var("OUT_DIR").expect("cargo sets OUT_DIR")).join("syntaxes.packdump");
    let full = two_face::syntax::extra_newlines().into_builder();
    let mut reduced = syntect::parsing::SyntaxSetBuilder::new();
    let mut kept = Vec::new();
    for syntax in full.syntaxes() {
        let mut syntax = syntax.clone();
        if SYNTAXES.contains(&syntax.name.as_str()) {
            kept.push(syntax.name.clone());
        } else {
            syntax.name.clear();
            syntax.file_extensions.clear();
            syntax.first_line_match = None;
            syntax.variables.clear();
            // `build` numbers a syntax's contexts in name order, so numbered names keep each reference's index.
            let count = syntax.contexts.len();
            syntax.contexts = (0..count).map(|ix| (format!("{ix:05}"), syntect::parsing::syntax_definition::Context::new(false))).collect();
        }
        reduced.add(syntax);
    }
    let missing: Vec<_> = SYNTAXES.iter().filter(|name| !kept.iter().any(|kept| kept == *name)).collect();
    assert!(missing.is_empty(), "two-face has no syntax {missing:?}; it has {:?}", full.syntaxes().iter().map(|syntax| &syntax.name).collect::<Vec<_>>());
    syntect::dumps::dump_to_file(&reduced.build(), out).expect("OUT_DIR is writable");
}

/// The bare binary's Dock icon: the AppIcon.icns bundle.sh puts in Agent.app. Skipped where only the Command Line
/// Tools are installed, which have no actool; the binary then keeps the generic icon.
fn dock_icon() {
    println!("cargo:rerun-if-changed=Icon/AppIcon.icon");
    let out = std::env::var("OUT_DIR").expect("cargo sets OUT_DIR");
    let compiled = std::process::Command::new("xcrun")
        .args(["actool", "Icon/AppIcon.icon", "--compile", &out, "--platform", "macosx", "--minimum-deployment-target", "11.0"])
        .args(["--app-icon", "AppIcon", "--output-partial-info-plist", &format!("{out}/AppIcon.plist")])
        .output()
        .is_ok_and(|output| output.status.success());
    let icns = format!("{out}/AppIcon.icns");
    if compiled && std::path::Path::new(&icns).is_file() {
        println!("cargo:rustc-env=ADE_DOCK_ICON={icns}");
    }
}
