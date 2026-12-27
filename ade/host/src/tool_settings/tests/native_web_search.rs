use super::*;

#[test]
fn native_web_search_is_on_by_default_and_preserves_other_settings() {
    let dirs = dirs();
    let path = settings_path(&dirs.home);
    write(&path, r#"{"code_mode":true,"future":{"keep":42}}"#);
    assert!(view(&dirs, false).native_web_search);
    for on in [false, true] {
        super::super::set_native_web_search(&dirs.home, on).unwrap();
        assert_eq!(view(&dirs, false).native_web_search, on);
        assert_eq!(read(&path), json!({"code_mode":true,"future":{"keep":42},"native_web_search":on}));
    }
    write(&path, "{");
    assert!(super::super::set_native_web_search(&dirs.home, true).is_err());
    assert_eq!(std::fs::read_to_string(path).unwrap(), "{");
}
