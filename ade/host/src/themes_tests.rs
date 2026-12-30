use super::*;

const NIGHT: &str = r##"{"name":"Night","appearance":"dark","canvas":"#101418","accent":"#7aa2f7"}"##;
const DAWN: &str = r##"{"name":"Dawn","mode":"light","colors":{"background":"oklch(0.98 0.01 80)"}}"##;
fn put(root: &Path, id: &str, text: &str) -> Result<(), String> {
    apply(root, Set { theme: Some(id), file: Some(text), appearance: None }, 1)
}

fn ids(root: &Path) -> Vec<String> {
    published(&dir(root)).0.into_iter().map(|theme| theme.id).collect()
}

#[test]
fn a_file_that_is_no_theme_leaves_the_one_that_was_there() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    put(root, "night", NIGHT).unwrap();
    let before = read(root).unwrap();
    let css = |css: &str| serde_json::json!({"name":"N","appearance":"dark","canvas":"#101418","accent":"#7aa2f7","css":css}).to_string();
    for (text, said) in [
        ("{".into(), "not valid JSON"),
        ("[]".into(), "one JSON object"),
        (r##"{"appearance":"dark","canvas":"#000000","accent":"#ffffff"}"##.into(), "needs a name"),
        (format!(r##"{{"name":"{}","appearance":"dark","canvas":"#000000","accent":"#ffffff"}}"##, "n".repeat(49)), "needs a name"),
        (r##"{"name":"N","canvas":"#000000","accent":"#ffffff"}"##.into(), "needs an appearance"),
        (r##"{"name":"N","appearance":"dark","version":2,"canvas":"#000000","accent":"#ffffff"}"##.into(), "version"),
        (r##"{"name":"N","appearance":"dark","canvas":"#000000"}"##.into(), "no colors"),
        (r#"{"name":"N","appearance":"dark","colors":{"text":"var(--x)","muted":"red;}","nope":"rgb(1 2 3)"}}"#.into(), "no colors"),
        (r##"{"name":"N","mode":"dark","colors":{"canvas":"#000000"}}"##.into(), "no colors"),
        (css("@import 'x.css';"), "loads files"),
        (css("a{background:url(https://x.test/a.png)}"), "loads files"),
        (css("a{background:URL( '//x.test' )}"), "loads files"),
        (css("a{background:-webkit-image-set('x.png' 1x)}"), "loads files"),
        (css(&"a".repeat(MAX_CSS + 1)), "KiB of CSS"),
        (" ".repeat(MAX_FILE as usize + 1), "larger than 512 KiB"),
    ] {
        let error = put(root, "night", &text).unwrap_err();
        assert!(error.contains(said), "{said}: {error}");
        assert_eq!(read(root).unwrap(), before, "{said}");
    }
    for fine in ["a{background:url(#mark)}", "a{background:url( 'data:image/png;base64,AA==' )}", "a::after{content:'@import url(x)'} /* url(x) */", "a{background:var(--theme-background-image)}"] {
        put(root, "night", &css(fine)).unwrap();
    }
    put(root, "dawn", &format!("\u{feff}{DAWN}")).unwrap();
    assert_eq!(ids(root), ["dawn", "night"]);
}

#[cfg(unix)]
#[test]
fn a_link_is_neither_read_nor_written_through() {
    let root = tempfile::tempdir().unwrap();
    let outside = root.path().join("outside.json");
    fs::write(&outside, NIGHT).unwrap();
    let root = &root.path().join("app");
    put(root, "dawn", DAWN).unwrap();
    std::os::unix::fs::symlink(&outside, dir(root).join("night.json")).unwrap();
    std::os::unix::fs::symlink(&outside, dir(root).join("dawn.png")).unwrap();
    std::os::unix::fs::symlink(&outside, dir(root).join(format!("dawn.json.staging-{}", std::process::id()))).unwrap();
    assert!(put(root, "night", DAWN).unwrap_err().contains("could not be backed up"));
    put(root, "dawn", NIGHT).unwrap();
    assert_eq!(fs::read_to_string(&outside).unwrap(), NIGHT);
    let read = read(root).unwrap();
    assert_eq!((read.themes.len(), &read.themes[0].background), (1, &None));
    assert!(read.skipped[0].contains("night.json: it is not a regular file"));
    // Nor does a pipe hold the reader up.
    let pipe = dir(root).join("pipe.json");
    assert!(std::process::Command::new("mkfifo").arg(&pipe).status().unwrap().success());
    assert_eq!(ids(root), ["dawn"]);
}
