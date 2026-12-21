//! Background activity profiles (T3 Code's `backgroundActivitySettings.ts` at 3f4e5a2): how often the window fetches
//! and probes in the background, and when it holds off. The choice is the `background_activity` key of
//! `settings.json`, `{profile, custom}`. `custom` stays in the file while a profile is chosen, so going back to Custom
//! gives the user's own values back; only a reset removes them.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

pub const KEY: &str = "background_activity";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "kebab-case")]
pub enum Profile {
    /// Pauses for a locked computer and for low power mode.
    #[default]
    Balanced,
    /// Probes more often and pauses only for a locked computer.
    Performance,
    /// No repeated `git fetch`, rare probes, and a pause on battery as well.
    BatterySaver,
    /// The user's own values.
    Custom,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct Values {
    /// Seconds between the fetches of automatic pull for a checkout whose thread details are open; 0 fetches once, as
    /// they open.
    pub git_fetch_seconds: u32,
    /// Seconds between health checks of the agent providers; 0 turns them off. No check is paced by it yet.
    pub health_check_seconds: u32,
    /// Seconds a reading of the lock, the battery and low power mode is good for.
    pub power_check_seconds: u32,
    pub pause_when_locked: bool,
    pub pause_on_low_power: bool,
    pub pause_on_battery: bool,
}

/// A profile with its values, as the settings page lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct Preset {
    pub profile: Profile,
    pub values: Values,
}

/// What the settings page shows of the choice.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, specta::Type)]
pub struct View {
    pub profile: Profile,
    /// The values in effect.
    pub values: Values,
    /// What Custom holds, also while a profile is chosen; the values in effect when the user has set none.
    pub custom: Values,
    /// The user has values of their own, which a reset would remove.
    pub has_custom: bool,
    /// `policy.json` sets the key, so it cannot be changed here.
    pub locked: bool,
    pub presets: Vec<Preset>,
}

/// The key as the file holds it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stored {
    pub profile: Profile,
    pub custom: Option<Values>,
}

pub const PROFILES: [Profile; 3] = [Profile::Balanced, Profile::Performance, Profile::BatterySaver];

/// A profile's values; Custom without values of its own starts from Balanced.
pub const fn preset(profile: Profile) -> Values {
    match profile {
        Profile::Performance => Values { git_fetch_seconds: 15, health_check_seconds: 60, power_check_seconds: 30, pause_when_locked: true, pause_on_low_power: false, pause_on_battery: false },
        Profile::BatterySaver => Values { git_fetch_seconds: 0, health_check_seconds: 900, power_check_seconds: 60, pause_when_locked: true, pause_on_low_power: true, pause_on_battery: true },
        Profile::Balanced | Profile::Custom => {
            Values { git_fetch_seconds: 30, health_check_seconds: 300, power_check_seconds: 30, pause_when_locked: true, pause_on_low_power: true, pause_on_battery: false }
        }
    }
}

/// Keeps each number where a probe can honor it: an interval is off (0) or between its floor and a day.
pub fn clamp(values: Values) -> Values {
    const DAY: u32 = 86_400;
    let interval = |seconds: u32, floor: u32| if seconds == 0 { 0 } else { seconds.clamp(floor, DAY) };
    Values {
        git_fetch_seconds: interval(values.git_fetch_seconds, 5),
        health_check_seconds: interval(values.health_check_seconds, 30),
        power_check_seconds: values.power_check_seconds.clamp(5, 3_600),
        ..values
    }
}

/// The key's value from `settings.json` or `policy.json`. Anything that is not a known profile reads as Balanced, a
/// field of `custom` that is missing or of another type takes Balanced's, and numbers are clamped, so a hand-edited
/// file never stops the window.
pub fn read(value: Option<&Value>) -> Stored {
    let Some(object) = value.and_then(Value::as_object) else { return Stored::default() };
    let profile = object.get("profile").cloned().and_then(|profile| serde_json::from_value(profile).ok()).unwrap_or_default();
    let custom = object.get("custom").and_then(Value::as_object).map(|custom| {
        let base = preset(Profile::Balanced);
        let seconds = |key: &str, default: u32| custom.get(key).and_then(Value::as_u64).map_or(default, |seconds| u32::try_from(seconds).unwrap_or(u32::MAX));
        let switch = |key: &str, default: bool| custom.get(key).and_then(Value::as_bool).unwrap_or(default);
        clamp(Values {
            git_fetch_seconds: seconds("git_fetch_seconds", base.git_fetch_seconds),
            health_check_seconds: seconds("health_check_seconds", base.health_check_seconds),
            power_check_seconds: seconds("power_check_seconds", base.power_check_seconds),
            pause_when_locked: switch("pause_when_locked", base.pause_when_locked),
            pause_on_low_power: switch("pause_on_low_power", base.pause_on_low_power),
            pause_on_battery: switch("pause_on_battery", base.pause_on_battery),
        })
    });
    Stored { profile, custom }
}

/// What to write for `stored`, or None when the key can go: Balanced with no values of the user's own.
pub fn write(stored: &Stored) -> Option<Value> {
    let mut object = Map::new();
    if stored.profile != Profile::Balanced {
        object.insert("profile".into(), json!(stored.profile));
    }
    if let Some(custom) = stored.custom {
        object.insert("custom".into(), json!(custom));
    }
    (!object.is_empty()).then_some(Value::Object(object))
}

pub fn effective(stored: &Stored) -> Values {
    match stored.profile {
        Profile::Custom => stored.custom.unwrap_or(preset(Profile::Custom)),
        profile => preset(profile),
    }
}

/// Picks a profile. The user's own values stay; Custom picked without any starts from the values in effect.
pub fn choose(stored: &Stored, profile: Profile) -> Stored {
    let custom = if profile == Profile::Custom { Some(stored.custom.unwrap_or(effective(stored))) } else { stored.custom };
    Stored { profile, custom }
}

/// Sets the user's own values and picks Custom.
pub fn customize(values: Values) -> Stored {
    Stored { profile: Profile::Custom, custom: Some(clamp(values)) }
}

pub fn view(stored: &Stored, locked: bool) -> View {
    let values = effective(stored);
    View {
        profile: stored.profile,
        values,
        custom: stored.custom.unwrap_or(values),
        has_custom: stored.custom.is_some(),
        locked,
        presets: PROFILES.map(|profile| Preset { profile, values: preset(profile) }).to_vec(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mine() -> Values {
        Values { git_fetch_seconds: 45, health_check_seconds: 120, power_check_seconds: 20, pause_when_locked: false, pause_on_low_power: true, pause_on_battery: true }
    }

    #[test]
    fn each_profile_resolves_to_its_preset_and_custom_to_its_own_values() {
        assert_eq!(read(None), Stored::default());
        assert_eq!(effective(&Stored::default()), preset(Profile::Balanced));
        assert_eq!(preset(Profile::Balanced).git_fetch_seconds, 30);
        assert_eq!((preset(Profile::Performance).git_fetch_seconds, preset(Profile::Performance).pause_on_low_power), (15, false));
        assert_eq!((preset(Profile::BatterySaver).git_fetch_seconds, preset(Profile::BatterySaver).pause_on_battery), (0, true));
        for profile in PROFILES {
            let stored = choose(&Stored::default(), profile);
            assert_eq!((effective(&stored), stored.custom), (preset(profile), None));
            assert_eq!(read(write(&stored).as_ref()), stored, "{profile:?} survives the file");
        }
        assert_eq!(write(&Stored::default()), None, "the default leaves no key behind");
        assert_eq!(write(&choose(&Stored::default(), Profile::Performance)), Some(json!({"profile": "performance"})));
        assert_eq!(effective(&customize(mine())), mine());
        assert_eq!(serde_json::to_value(Profile::BatterySaver).unwrap(), json!("battery-saver"));
    }

    #[test]
    fn custom_keeps_its_values_across_a_switch_to_a_profile_and_back() {
        let custom = customize(mine());
        let file = write(&custom).unwrap();
        assert_eq!(file["profile"], "custom");
        // To Performance: its preset is in effect and the user's values are still in the file.
        let switched = choose(&read(Some(&file)), Profile::Performance);
        let file = write(&switched).unwrap();
        assert_eq!(effective(&switched), preset(Profile::Performance));
        assert_eq!(file, json!({"profile": "performance", "custom": mine()}));
        assert_eq!((view(&switched, false).custom, view(&switched, false).has_custom), (mine(), true));
        // Through Balanced, whose name is not written, and back.
        let balanced = choose(&read(Some(&file)), Profile::Balanced);
        assert_eq!(write(&balanced), Some(json!({"custom": mine()})));
        let back = choose(&read(write(&balanced).as_ref()), Profile::Custom);
        assert_eq!(effective(&back), mine());
        assert_eq!(back, custom);
        // Only a reset removes them: Custom then starts from the values in effect.
        let reset = Stored::default();
        assert_eq!(write(&reset), None);
        let fresh = choose(&choose(&reset, Profile::BatterySaver), Profile::Custom);
        assert_eq!((effective(&fresh), fresh.custom), (preset(Profile::BatterySaver), Some(preset(Profile::BatterySaver))));
    }

    #[test]
    fn a_broken_value_reads_as_balanced_and_numbers_are_clamped() {
        for broken in [json!(null), json!("performance"), json!(7), json!([]), json!({"profile": "turbo"}), json!({"profile": 3, "custom": "fast"})] {
            assert_eq!(read(Some(&broken)), Stored::default(), "{broken}");
        }
        // A custom with fields missing, of another type or out of range still reads, field by field.
        let partial = read(Some(
            &json!({"profile": "custom", "custom": {"git_fetch_seconds": 2, "health_check_seconds": "often", "power_check_seconds": 999_999, "pause_on_battery": true, "pause_when_locked": 1}}),
        ));
        let balanced = preset(Profile::Balanced);
        assert_eq!(partial.profile, Profile::Custom);
        assert_eq!(partial.custom, Some(Values { git_fetch_seconds: 5, health_check_seconds: balanced.health_check_seconds, power_check_seconds: 3_600, pause_on_battery: true, ..balanced }));
        let clamped = clamp(Values { git_fetch_seconds: 0, health_check_seconds: 1, power_check_seconds: 0, ..balanced });
        assert_eq!((clamped.git_fetch_seconds, clamped.health_check_seconds, clamped.power_check_seconds), (0, 30, 5), "0 is off, not too small");
        assert_eq!(clamp(Values { git_fetch_seconds: u32::MAX, ..balanced }).git_fetch_seconds, 86_400);
        assert_eq!(read(Some(&json!({"custom": {"git_fetch_seconds": u64::MAX}}))).custom.unwrap().git_fetch_seconds, 86_400);
        let locked = view(&read(Some(&json!({"profile": "battery-saver"}))), true);
        assert!(locked.locked && locked.profile == Profile::BatterySaver && !locked.has_custom && locked.presets.len() == 3);
    }
}
