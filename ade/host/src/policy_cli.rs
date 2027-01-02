//! Offline administration commands. Never start the window or modify system preferences.
use crate::automations::crypto::{hex, sha256};
use ade_core::{policy, store};
use serde_json::Value;
use std::{fs, path::Path};

const USAGE: &str = "Usage: Agent policy check <file> | show | settings | templates <dir> [--policy <file>] | sign <file> --key <private key file> --url <https address>";
const ADMX: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<policyDefinitions revision="1.0" schemaVersion="1.0" xmlns="http://schemas.microsoft.com/GroupPolicy/2006/07/PolicyDefinitions">
<policyNamespaces><target prefix="agent" namespace="Rokartur.Agent"/></policyNamespaces>
<resources minRequiredRevision="1.0"/>
<supportedOn><definitions><definition name="AgentInstalled" displayName="$(string.Agent)"/></definitions></supportedOn>
<categories><category name="Agent" displayName="$(string.Agent)"/></categories>
<policies><policy name="ManagedPolicy" class="Machine" displayName="$(string.Policy)" explainText="$(string.Help)" presentation="$(presentation.ManagedPolicy)" key="SOFTWARE\Policies\Rokartur\Agent">
<parentCategory ref="Agent"/><supportedOn ref="AgentInstalled"/>
<elements><text id="Policy" valueName="Policy" required="true" maxLength="32767"/></elements>
</policy></policies></policyDefinitions>"#;
const ADML: &str = r#"<?xml version="1.0" encoding="utf-8"?>
<policyDefinitionResources revision="1.0" schemaVersion="1.0" xmlns="http://schemas.microsoft.com/GroupPolicy/2006/07/PolicyDefinitionResources">
<displayName>Agent</displayName><description>Agent managed policy</description>
<resources><stringTable><string id="Agent">Agent</string><string id="Policy">Managed policy</string><string id="Help">Enter a single line of JSON validated with Agent policy check. Do not include secrets. Restart Agent after deployment.</string></stringTable>
<presentationTable><presentation id="ManagedPolicy"><textBox refId="Policy"><label>Policy JSON</label></textBox></presentation></presentationTable>
</resources></policyDefinitionResources>"#;

fn profile(json: &str) -> String {
    let escaped = json.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;");
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0"><dict>
<key>PayloadType</key><string>Configuration</string>
<key>PayloadScope</key><string>System</string>
<key>PayloadIdentifier</key><string>com.rokartur.agent.management</string>
<key>PayloadDisplayName</key><string>Agent managed policy</string>
<key>PayloadUUID</key><string>2D681350-32AF-420D-9F4A-581DBDA92093</string>
<key>PayloadVersion</key><integer>1</integer>
<key>PayloadContent</key><array><dict>
<key>PayloadType</key><string>com.rokartur.agent</string>
<key>PayloadIdentifier</key><string>com.rokartur.agent.management.policy</string>
<key>PayloadUUID</key><string>FDCC61DF-A5CD-40D9-9A98-931374909A56</string>
<key>PayloadVersion</key><integer>1</integer>
<key>Policy</key><string>{escaped}</string>
</dict></array></dict></plist>"#
    )
}

/// The policy in `file` as it is written. What a pointer to a remote policy points at is not read.
fn document(file: &str) -> Result<Value, String> {
    let doc: Value = policy::read_document(Path::new(file))?.ok_or_else(|| format!("{file}: file not found"))?;
    policy::parse(doc.clone()).map_err(|error| format!("{file}: {error}"))?;
    Ok(doc)
}
fn check(file: &str) -> Result<String, String> {
    document(file)?;
    let (source, doc) = policy::draft(Path::new(file))?.ok_or_else(|| format!("{file}: file not found"))?;
    let place = if source == file { String::new() } else { format!(" at {source}") };
    Ok(format!("Valid policy{place}. SHA-256 {}", hex(&sha256(doc.to_string().as_bytes()))))
}
fn sign(file: &str, key: &str, url: &str) -> Result<String, String> {
    let doc = document(file)?;
    if doc.get("remote").is_some() {
        return Err(format!("{file} points at a remote policy. Sign the policy to publish there instead."));
    }
    let private_key = fs::read_to_string(key).map_err(|error| format!("{key}: {error}"))?;
    policy::sign(&doc, url, &private_key)
}
fn templates(dir: &str, json: Option<String>) -> Result<String, String> {
    let root = Path::new(dir);
    let mut files = vec![("windows/agent.admx", ADMX.to_owned()), ("windows/en-US/agent.adml", ADML.to_owned())];
    if let Some(json) = json {
        files.push(("macos/agent.mobileconfig", profile(&json)))
    }
    let mut output = Vec::new();
    for (relative, text) in files {
        let file = root.join(relative);
        fs::create_dir_all(file.parent().unwrap()).and_then(|_| fs::write(&file, text)).map_err(|e| format!("{}: {e}", file.display()))?;
        output.push(file.display().to_string());
    }
    Ok(output.join("\n"))
}
fn execute(args: &[&str]) -> Result<String, String> {
    match args {
        ["check", file] => check(file),
        ["show"] => match policy::installed()? {
            None => Ok(format!("No managed policy. File location: {}", policy::file().display())),
            Some((source, doc)) => {
                let fingerprint = hex(&sha256(doc.to_string().as_bytes()));
                let policy = policy::parse(doc)?;
                Ok(format!("Installed source: {source}\nOwner: {}\nSHA-256: {fingerprint}\nRestart Agent to apply changes.", policy.owner()))
            }
        },
        ["settings"] => serde_json::to_string_pretty(&store::Settings::default()).map_err(|e| e.to_string()),
        ["templates", dir] => templates(dir, None),
        ["templates", dir, "--policy", file] => templates(dir, Some(document(file)?.to_string())),
        ["sign", file, "--key", key, "--url", url] | ["sign", file, "--url", url, "--key", key] => sign(file, key, url),
        ["--help"] | ["-h"] => Ok(USAGE.to_owned()),
        _ => Err(USAGE.to_owned()),
    }
}
pub fn run(args: &[String]) -> Option<i32> {
    if args.get(1)?.as_str() != "policy" {
        return None;
    }
    Some(match execute(&args[2..].iter().map(String::as_str).collect::<Vec<_>>()) {
        Ok(output) => {
            println!("{output}");
            0
        }
        Err(error) => {
            eprintln!("{error}");
            1
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// The test key of RFC 8032, test 1, in the PKCS#8 openssl writes. Its public half is `PUBLIC`.
    const SEED: [u8; 32] = [
        0x9d, 0x61, 0xb1, 0x9d, 0xef, 0xfd, 0x5a, 0x60, 0xba, 0x84, 0x4a, 0xf4, 0x92, 0xec, 0x2c, 0xc4, 0x44, 0x49, 0xc5, 0x69, 0x7b, 0x32, 0x69, 0x19, 0x70, 0x3b, 0xac, 0x03, 0x1c, 0xae, 0x7f, 0x60,
    ];
    const PUBLIC: &str = "-----BEGIN PUBLIC KEY-----\nMCowBQYDK2VwAyEA11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=\n-----END PUBLIC KEY-----\n";

    #[test]
    fn a_policy_is_signed_for_an_address_and_a_pointer_is_checked_at_its_own() {
        use base64::Engine as _;

        let dir = tempfile::tempdir().unwrap();
        let save = |name: &str, text: String| {
            let path = dir.path().join(name);
            fs::write(&path, text).unwrap();
            path.display().to_string()
        };
        let der = [b"\x30\x2e\x02\x01\x00\x30\x05\x06\x03\x2b\x65\x70\x04\x22\x04\x20", &SEED[..]].concat();
        let kind = "PRIVATE KEY";
        let key = save("key.pem", format!("-----BEGIN {kind}-----\n{}\n-----END {kind}-----\n", base64::engine::general_purpose::STANDARD.encode(der)));
        let policy = save("policy.json", json!({"schemaVersion": 1, "organization": "Orchard", "limits": {"mcpGateway": false}}).to_string());
        // Nothing listens on port 9, so the check of the pointer fails at the download.
        let pointer =
            save("pointer.json", json!({"schemaVersion": 1, "organization": "Orchard", "remote": {"url": "https://127.0.0.1:9/agent.jwt", "publicKeys": [PUBLIC], "required": false}}).to_string());

        let url = "https://it.example.org/agent.jwt";
        let token = execute(&["sign", &policy, "--key", &key, "--url", url]).unwrap();
        assert_eq!(token, execute(&["sign", &policy, "--url", url, "--key", &key]).unwrap());
        assert_eq!(token.split('.').count(), 3);
        assert!(execute(&["sign", &pointer, "--key", &key, "--url", url]).unwrap_err().ends_with("points at a remote policy. Sign the policy to publish there instead."));
        assert!(execute(&["sign", &policy, "--key", &policy, "--url", url]).is_err());
        assert!(execute(&["sign", &policy, "--key", &key, "--url", "http://it.example.org/"]).is_err());

        assert!(execute(&["check", &policy]).unwrap().starts_with("Valid policy. SHA-256 "));
        assert!(execute(&["check", &pointer]).unwrap_err().ends_with("https://127.0.0.1:9/agent.jwt: it cannot be downloaded"));

        // A pointer goes into the profile as it is, without a download.
        let out = dir.path().join("templates");
        execute(&["templates", out.to_str().unwrap(), "--policy", &pointer]).unwrap();
        assert!(fs::read_to_string(out.join("macos/agent.mobileconfig")).unwrap().contains("https://127.0.0.1:9/agent.jwt"));
    }
}
