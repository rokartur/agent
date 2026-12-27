//! Offline administration commands. Never start the window or modify system preferences.
use crate::automations::crypto::{hex, sha256};
use ade_core::{policy, store};
use serde_json::Value;
use std::{fs, path::Path};

const USAGE: &str = "Usage: Agent policy check <file> | show | settings | templates <dir> [--policy <file>]";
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

fn check(file: &str) -> Result<String, String> {
    let doc: Value = policy::read_document(Path::new(file))?.ok_or_else(|| format!("{file}: file not found"))?;
    policy::parse(doc.clone()).map_err(|error| format!("{file}: {error}"))?;
    Ok(doc.to_string())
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
        ["check", file] => Ok(format!("Valid policy. SHA-256 {}", hex(&sha256(check(file)?.as_bytes())))),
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
        ["templates", dir, "--policy", file] => templates(dir, Some(check(file)?)),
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
    #[test]
    fn invalid_policy_cannot_generate_templates() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("bad.json");
        fs::write(&path, r#"{"max_mode":"bad"}"#).unwrap();
        let file = path.to_str().unwrap();
        assert!(execute(&["templates", dir.path().to_str().unwrap(), "--policy", file]).unwrap_err().contains("max_mode"));
        assert!(!dir.path().join("windows").exists());
        assert!(execute(&["check", file]).is_err());
        fs::write(&path, r#"{"max_mode":"ask","max_mode":"full-access"}"#).unwrap();
        assert!(execute(&["check", file]).unwrap_err().contains("duplicate policy key"));
        assert!(execute(&["templates", dir.path().to_str().unwrap(), "--policy", file]).is_err());
        assert!(!dir.path().join("windows").exists());
        assert!(execute(&["settings"]).unwrap().contains("keep_awake"));
    }
}
