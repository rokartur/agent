//! The keys of the cloud speech providers. A key itself is in the system's keychain and nowhere else; the app's
//! settings hold where it is, `keychain:<item>`, or the reference the user gave instead: a keychain item of their own
//! or a field of 1Password. Whether a provider has a key is read from the settings, so no keychain is opened, and no
//! system prompt shown, before a recording needs it.

use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};

use ade_core::store::Store;
use serde::Serialize;

use super::cloud::{Provider, Why, is_key};

/// T3 Code's name for them in the settings.
const SETTING: &str = "cloudSpeechCredentials";

/// Where the key the user typed or signed in for is kept.
fn item(provider: Provider) -> String {
    format!("agent-voice-{}", provider.id())
}

fn own(provider: Provider) -> String {
    format!("keychain:{}", item(provider))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, specta::Type)]
#[serde(rename_all = "lowercase")]
pub enum KeySource {
    None,
    /// A key given to Agent, in the system's keychain.
    Saved,
    /// A reference of the user's: to an item of their own, or to 1Password.
    Reference,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct CloudProvider {
    pub id: Provider,
    pub label: String,
    pub company: String,
    pub key: KeySource,
}

#[derive(Clone, Debug, PartialEq, Serialize, specta::Type)]
pub struct CloudVoice {
    pub providers: Vec<CloudProvider>,
    /// Why the keys cannot be changed here; None when they can.
    pub locked: Option<String>,
    /// 1Password is connected, so a key may be given as an `op://` reference.
    pub onepassword: bool,
}

/// Where the settings say `provider`'s key is.
pub(super) fn reference(store: &Store, provider: Provider) -> Option<String> {
    let kept = &store.layers("").user[SETTING][provider.id()];
    kept.as_str().filter(|reference| is_reference(reference)).map(str::to_string)
}

/// How often the user gave or took back each provider's key since the app started. A key put in place of another has the
/// same reference: this tells them apart without opening the keychain again.
static CHANGES: [AtomicU64; Provider::ALL.len()] = [const { AtomicU64::new(0) }; Provider::ALL.len()];

fn changes(provider: Provider) -> &'static AtomicU64 {
    &CHANGES[provider as usize]
}

/// Where a key is, and which of those kept there it is: equal while the key is the same one.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Place {
    pub(super) reference: String,
    change: u64,
}

#[cfg(test)]
impl Place {
    pub(super) fn test(reference: &str, change: u64) -> Option<Place> {
        Some(Place { reference: reference.into(), change })
    }
}

pub(super) fn place(store: &Store, provider: Provider) -> Option<Place> {
    let change = changes(provider).load(Ordering::SeqCst);
    reference(store, provider).map(|reference| Place { reference, change })
}

fn is_reference(text: &str) -> bool {
    text.strip_prefix("keychain:").is_some_and(|item| !item.is_empty()) || text.starts_with("op://")
}

pub(super) fn view(store: &Store) -> CloudVoice {
    let providers = Provider::ALL.into_iter().map(|id| {
        let key = match reference(store, id) {
            None => KeySource::None,
            Some(at) if at == own(id) => KeySource::Saved,
            Some(_) => KeySource::Reference,
        };
        CloudProvider { id, label: id.label().into(), company: id.company().into(), key }
    });
    CloudVoice { providers: providers.collect(), locked: locked(store), onepassword: crate::secret_provider::connected(store) }
}

fn locked(store: &Store) -> Option<String> {
    store.locked(&[SETTING]).then(|| format!("{} locks the voice keys.", store.policy.owner()))
}

/// The key `reference` leads to. Its failure is never the value or what a tool said of it.
pub(super) fn read(provider: Provider, reference: Option<&str>) -> Result<String, Why> {
    let reference = reference.ok_or(Why::MissingKey)?;
    let read = ade_core::agents::secrets(&[(provider.id().to_string(), reference.to_string())]);
    let key = read.ok().and_then(|mut read| read.pop()).map(|(_, key)| key.trim().to_string());
    key.filter(|key| is_key(key)).ok_or(Why::UnreadableKey)
}

/// Keeps what the user gave as `provider`'s key: a key goes to the keychain, a reference is tried and then kept as it
/// is. The one before stays in use until the new one is in place.
pub(super) fn save(store: &Mutex<Store>, provider: Provider, given: &str) -> Result<(), String> {
    let given = given.trim();
    let (before, connected) = {
        let store = store.lock().unwrap();
        if let Some(reason) = locked(&store) {
            return Err(reason);
        }
        (reference(&store, provider), crate::secret_provider::connected(&store))
    };
    let kept = if is_reference(given) {
        if given.starts_with("op://") && !connected {
            return Err("Add 1Password in Settings → Secrets first.".into());
        }
        read(provider, Some(given)).map_err(|_| "Agent could not read a key at this reference. Check it and try again.")?;
        given.to_string()
    } else {
        if !is_key(given) {
            return Err("Enter an API key, not a URL or secret reference.".into());
        }
        let written = ade_core::keychain::write(&item(provider), given);
        // Even a write that failed may have taken the one before away.
        changes(provider).fetch_add(1, Ordering::SeqCst);
        written?;
        own(provider)
    };
    if before.as_deref() != Some(&kept) {
        // Bound first: held into the `if`, the lock would not open again for `forget`.
        let set = store.lock().unwrap().set_key(None, &[SETTING, provider.id()], Some(kept.clone().into()));
        if let Err(error) = set {
            if kept == own(provider) {
                let _ = ade_core::keychain::remove(&item(provider));
            }
            return Err(error);
        }
        if before.as_deref() == Some(&own(provider)) {
            // The key it replaced is of no use to anyone.
            let _ = ade_core::keychain::remove(&item(provider));
        }
    }
    Ok(())
}

/// Forgets `provider`'s key: an item Agent made is removed, one the user pointed at stays theirs.
pub(super) fn forget(store: &Mutex<Store>, provider: Provider) -> Result<(), String> {
    let before = {
        let store = store.lock().unwrap();
        if let Some(reason) = locked(&store) {
            return Err(reason);
        }
        reference(&store, provider)
    };
    if before.as_deref() == Some(&own(provider)) {
        ade_core::keychain::remove(&item(provider))?;
    }
    store.lock().unwrap().set_key(None, &[SETTING, provider.id()], None)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn store() -> (tempfile::TempDir, Mutex<Store>) {
        let dir = tempfile::Builder::new().prefix("ade-w2-voice-keys-").tempdir().unwrap();
        let store = Store::open(dir.path()).unwrap();
        (dir, Mutex::new(store))
    }

    #[test]
    fn the_view_says_where_a_key_is_and_never_what_it_is() {
        let (_dir, store) = store();
        let keys = |store: &Mutex<Store>| view(&store.lock().unwrap()).providers.into_iter().map(|provider| provider.key).collect::<Vec<_>>();
        assert_eq!(keys(&store), [KeySource::None; 4]);
        let set = |provider: &str, value: serde_json::Value| store.lock().unwrap().set_key(None, &[SETTING, provider], Some(value)).unwrap();
        set("openai", json!("keychain:agent-voice-openai"));
        set("xai", json!("op://Work/xAI/key"));
        set("openrouter", json!("keychain:my-own"));
        // A key someone wrote into the file by hand is no reference: it is not used and not shown.
        set("elevenlabs", json!("sk-plain"));
        assert_eq!(keys(&store), [KeySource::Saved, KeySource::Reference, KeySource::Reference, KeySource::None]);
        let view = serde_json::to_string(&view(&store.lock().unwrap())).unwrap();
        assert!(!view.contains("sk-plain") && !view.contains("op://") && !view.contains("keychain:"), "{view}");
        assert!(view.starts_with(r#"{"providers":[{"id":"openai","label":"OpenAI","company":"OpenAI","key":"saved"}"#), "{view}");
    }

    #[test]
    fn a_key_put_in_place_of_another_is_another_at_the_same_reference() {
        let (_dir, store) = store();
        let now = || place(&store.lock().unwrap(), Provider::Elevenlabs);
        assert_eq!(now(), None);
        store.lock().unwrap().set_key(None, &[SETTING, "elevenlabs"], Some(json!("keychain:agent-voice-elevenlabs"))).unwrap();
        let first = now().unwrap();
        assert_eq!(now().as_ref(), Some(&first));
        changes(Provider::Elevenlabs).fetch_add(1, Ordering::SeqCst);
        let second = now().unwrap();
        assert!(second != first && second.reference == first.reference);
    }

    #[test]
    fn a_missing_or_unreadable_key_names_the_provider_and_nothing_else() {
        let missing = read(Provider::Openai, None).unwrap_err();
        assert_eq!(Provider::Openai.failure(missing).to_string(), "cloud-failed: Add your OpenAI API key in Settings → Voice.");
        let gone = read(Provider::Xai, Some("keychain:ade-w2-voice-nothing-here")).unwrap_err();
        let gone = Provider::Xai.failure(gone);
        assert!(gone.message.starts_with("Couldn’t read the xAI API key.") && gone.message.ends_with("No audio was sent to xAI."), "{gone}");
        assert!(!gone.message.contains("ade-w2-voice-nothing-here"));
    }

    #[test]
    fn what_is_no_key_is_refused_before_anything_is_written() {
        let (dir, store) = store();
        for given in ["", "https://openrouter.ai/keys", "two words", "keychain:", "op://Work/xAI/key", "keychain:ade-w2-voice-nothing-here"] {
            assert!(save(&store, Provider::Openrouter, given).is_err(), "{given:?}");
        }
        assert!(!std::fs::read_to_string(dir.path().join("settings.json")).unwrap_or_default().contains(SETTING));
        // Nothing kept, so nothing of the keychain is asked for.
        assert_eq!(forget(&store, Provider::Openrouter), Ok(()));
    }
}
