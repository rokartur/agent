//! What `AGENT_FEATURE_FLAGS` turns on in the app.

/// T3 Code's `T3CODE_FEATURE_FLAGS` rule, as the CLI reads `AGENT_FEATURE_FLAGS`: a comma-separated list in which a
/// bare name turns a flag on and `name=value` sets it, the last entry winning; a value that is not a boolean leaves
/// the flag off.
pub fn flag_on(list: Option<&str>, flag: &str) -> bool {
    let mut on = false;
    for entry in list.unwrap_or_default().split(',') {
        let (name, value) = match entry.split_once('=') {
            Some((name, value)) => (name, Some(value.trim().to_ascii_lowercase())),
            None => (entry, None),
        };
        if name.trim() == flag {
            on = matches!(value.as_deref(), None | Some("true" | "yes" | "on" | "y" | "1"));
        }
    }
    on
}

/// Whether the flag is on in this app's environment.
pub fn enabled(flag: &str) -> bool {
    flag_on(std::env::var("AGENT_FEATURE_FLAGS").ok().as_deref(), flag)
}

/// Phones and tablets, simulators included, are set aside for now: without `phones` the app shows none of their
/// options, looks for no device and gives agents no device tools. What was set up before stays saved.
pub fn phones() -> bool {
    enabled("phones")
}
