use super::*;

const NIGHT: &str = r##"{"name":"Night","appearance":"dark","canvas":"#101418","accent":"#7aa2f7"}"##;
const DAWN: &str = r##"{"name":"Dawn","mode":"light","colors":{"background":"oklch(0.98 0.01 80)"}}"##;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

fn put(root: &Path, id: &str, text: &str) -> Result<(), String> {
    apply(root, Set { theme: Some(id), file: Some(text), appearance: None }, 1)
}

fn ids(root: &Path) -> Vec<String> {
    published(&dir(root)).0.into_iter().map(|theme| theme.id).collect()
}

/// CFG-18's edge: the ids of the modes and of the built-in themes stay theirs, however a file with one got there.
#[test]
fn reserved_and_malformed_ids_are_refused_when_published_and_passed_over_when_found() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    put(root, "night", NIGHT).unwrap();
    let before = selection(root).unwrap();
    for id in ["system", "light", "dark", "agent", "grove", "ocean", "ember", "iris", "", "Night", "-night", "no ch", "../night", "a/b", "noc\u{105}", &"n".repeat(49)] {
        let error = put(root, id, NIGHT).unwrap_err();
        assert!(error.contains("not a valid theme id"), "{id}: {error}");
    }
    for id in ["system", "light", "dark", "missing"] {
        assert!(apply(root, Set { theme: Some(id), ..Set::default() }, 2).unwrap_err().contains("not a built-in or published theme. Available: agent, grove, ocean, ember, iris, night."), "{id}");
    }
    assert_eq!(selection(root).unwrap(), before);
    // Put there by hand, past the check.
    for id in ["system", "light", "dark", "grove", "Night2"] {
        fs::write(dir(root).join(format!("{id}.json")), NIGHT).unwrap();
        assert!(image(&dir(root), id).unwrap_err().contains("not a valid theme id"));
    }
    let (themes, skipped) = published(&dir(root));
    assert_eq!(themes.iter().map(|theme| theme.id.as_str()).collect::<Vec<_>>(), ["night"]);
    assert_eq!(skipped.len(), 5, "{skipped:?}");
    put(root, &"n".repeat(48), DAWN).unwrap();
}

#[test]
fn a_background_holds_sixteen_megabytes_and_not_a_byte_more() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    put(root, "night", NIGHT).unwrap();
    let dir = dir(root);
    let revision = |root: &Path| read(root).unwrap().themes[0].background.clone();
    assert_eq!(revision(root), None);
    assert!(image(&dir, "night").unwrap_err().contains("no background"));
    let sized = |name: &str, len: u64| {
        let mut file = fs::File::create(dir.join(name)).unwrap();
        file.write_all(PNG).unwrap();
        file.set_len(len).unwrap();
    };
    sized("night.png", MAX_BACKGROUND);
    let first = revision(root).unwrap();
    assert_eq!(image(&dir, "night").unwrap().len() as u64, 16 * 1024 * 1024);
    sized("night.png", MAX_BACKGROUND + 1);
    assert_eq!(revision(root), None);
    assert!(image(&dir, "night").is_err());
    // One too large does not hide a smaller one after it, and an earlier kind wins.
    sized("night.jpeg", 100);
    let second = revision(root).unwrap();
    assert_ne!(first, second);
    fs::write(dir.join("night.webp"), b"RIFF\0\0\0\0WEBPVP8 ").unwrap();
    assert_eq!(image(&dir, "night").unwrap()[..4], *b"RIFF");
    // What is not an image never reaches a window as one.
    fs::write(dir.join("night.webp"), "<svg onload=alert(1)>").unwrap();
    assert!(image(&dir, "night").unwrap_err().contains("not a JPEG, PNG or WebP"));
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

#[test]
fn a_theme_past_the_folders_limits_is_taken_back() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    for n in 0..MAX_FILES {
        put(root, &format!("t{n:02}"), NIGHT).unwrap();
    }
    // Last by name, it would go unread; first, it would push another one out.
    for id in ["zz", "a"] {
        assert!(put(root, id, NIGHT).unwrap_err().contains("at most 32 themes"), "{id}");
        assert!(!dir(root).join(format!("{id}.json")).exists());
    }
    put(root, "t00", DAWN).unwrap();
    assert_eq!(ids(root).len(), MAX_FILES);
    let heavy = |n: usize| serde_json::json!({"name": "Heavy", "appearance": "dark", "canvas": "#101418", "accent": "#7aa2f7", "note": "x".repeat(n)}).to_string();
    for n in 0..4 {
        put(root, &format!("t{n:02}"), &heavy(500 * 1024)).unwrap();
    }
    let before = read(root).unwrap();
    assert!(put(root, "t04", &heavy(100 * 1024)).unwrap_err().contains("2 MiB"));
    assert_eq!(read(root).unwrap(), before);
}

#[test]
fn a_set_has_a_time_of_its_own_and_a_failed_one_undoes_the_theme() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    apply(root, Set { appearance: Some("dark"), ..Set::default() }, 100).unwrap();
    put(root, "night", NIGHT).unwrap();
    let first = selection(root).unwrap();
    assert_eq!(first, Selection { theme: Some("night".into()), theme_set_at: 101, appearance: Some("dark".into()), appearance_set_at: 100 });
    // Again within the same millisecond, or with the clock set back, is still heard.
    put(root, "night", NIGHT).unwrap();
    assert_eq!(selection(root).unwrap().theme_set_at, 102);
    clear(root).unwrap();
    assert_eq!(selection(root).unwrap(), Selection { theme: None, theme_set_at: 102, ..first });
    apply(root, Set { theme: Some(STOCK), appearance: Some("system"), file: None }, 50).unwrap();
    assert_eq!(selection(root).unwrap(), Selection { theme: Some(STOCK.into()), theme_set_at: 103, appearance: Some("system".into()), appearance_set_at: 103 });
    for (set, said) in
        [(Set::default(), "themeId"), (Set { file: Some(NIGHT), ..Set::default() }, "themeId"), (Set { theme: Some("grove"), appearance: Some("dim"), file: None }, "\"light\", \"dark\"")]
    {
        assert!(apply(root, set, 60).unwrap_err().contains(said));
    }
    // The choice cannot be read, so it is not written over, and the theme published for it goes back.
    fs::write(selected(root), "{ half").unwrap();
    assert!(put(root, "night", DAWN).unwrap_err().contains("could not be saved"));
    assert!(put(root, "new", DAWN).is_err());
    assert_eq!(fs::read_to_string(dir(root).join("night.json")).unwrap(), NIGHT);
    assert_eq!(ids(root), ["night"]);
    assert!(names(&dir(root)).iter().all(|name| !name.contains("staging")));
}

#[test]
fn writers_take_turns() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    std::thread::scope(|scope| {
        for n in 0..8 {
            scope.spawn(move || put(root, &format!("t{n}"), NIGHT).unwrap());
        }
    });
    assert_eq!(ids(root).len(), 8);
    assert_eq!(selection(root).unwrap().theme_set_at, 8, "no set was lost");
}

#[test]
fn any_change_in_the_folder_changes_what_is_watched() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    let mut seen = signature(root);
    let mut changed = |what: &str| {
        let now = signature(root);
        assert!(std::mem::replace(&mut seen, now) != signature(root), "{what}");
    };
    put(root, "night", NIGHT).unwrap();
    changed("published");
    fs::write(dir(root).join("night.jpg"), "x").unwrap();
    changed("image added");
    fs::write(dir(root).join("night.jpg"), "xy").unwrap();
    changed("image changed");
    fs::remove_file(dir(root).join("night.json")).unwrap();
    changed("removed");
    clear(root).unwrap();
    changed("cleared");
}

#[test]
fn an_agent_reads_the_themes_and_a_guide_whose_selectors_exist() {
    let root = tempfile::tempdir().unwrap();
    let root = root.path();
    assert_eq!(for_agent(root, None).unwrap()["current"], "");
    put(root, "night", NIGHT).unwrap();
    let read = for_agent(root, Some("night")).unwrap();
    assert_eq!(read["published"], json!([{"id":"night","name":"Night","hasCss":false,"hasBackground":false}]));
    assert_eq!((&read["current"], &read["theme"]["canvas"]), (&json!("night"), &json!("#101418")));
    assert!(for_agent(root, Some("grove")).unwrap_err().contains("Available: night."));
    let web = Path::new(env!("CARGO_MANIFEST_DIR")).join("../web/src");
    let sources: String = names(&web).iter().filter(|name| name.ends_with(".tsx") && !name.contains(".test.")).map(|name| fs::read_to_string(web.join(name)).unwrap()).collect();
    for (selector, _) in HOOKS {
        assert!(read["guide"].as_str().unwrap().contains(selector));
        if let Some(class) = selector.strip_prefix('.') {
            assert!(sources.contains(class), "{class} is in no component");
        }
    }
    // The ids and names here are the windows' own.
    let model = fs::read_to_string(web.join("appearance-themes.ts")).unwrap();
    for id in BUILT_IN.into_iter().chain(MODES).chain(TOKENS).chain(ROLES) {
        assert!(model.contains(&format!("\"{id}\"")) || model.contains(&format!("{id}:")), "{id}");
    }
}
