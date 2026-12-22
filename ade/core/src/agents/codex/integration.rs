//! Optional interfaces of the local Codex app-server.
use super::{Codex, ConfigOption, Event, PermissionOption, Value, json, rpc, text};

/// Codex reads managed policy, including requirements.toml and MDM.
/// Never resume a formerly unrestricted thread with that permission when
/// the current policy has dropped it.
pub(super) fn constrain(params: &mut Value, response: &Value) -> Result<bool, String> {
    let requirements = &response["requirements"];
    let allowed = &requirements["allowedSandboxModes"];
    if allowed.is_null() {
        return Ok(false);
    }
    let modes = allowed.as_array().ok_or("Codex returned an invalid sandbox policy.")?;
    if modes.iter().any(|mode| mode == "danger-full-access") {
        return Ok(false);
    }
    let sandbox = ["read-only", "workspace-write"].into_iter().find(|mode| modes.iter().any(|v| v == mode)).ok_or("Codex policy does not allow a supported sandbox.")?;
    let policies = &requirements["allowedApprovalPolicies"];
    let review = ["on-request", "untrusted"]
        .into_iter()
        .find(|value| policies.is_null() || policies.as_array().is_some_and(|list| list.iter().any(|v| v == value)))
        .ok_or("Codex policy does not allow supervised approvals.")?;
    params["sandbox"] = json!(sandbox);
    params["approvalPolicy"] = json!(review);
    Ok(true)
}

pub(super) fn options(mut options: Vec<ConfigOption>, supervised: bool) -> Vec<ConfigOption> {
    if supervised
        && let Some(option) = options.iter_mut().find(|o| o.category == "mode")
        && let Some(code) = option.choices.iter_mut().find(|c| c.value == "code")
    {
        code.name = "Supervised".into();
        code.description = "Your organization limits the sandbox and requires review.".into();
    }
    options
}

impl Codex {
    /// Called only after a separate send-to-OpenAI confirmation.
    pub async fn upload_feedback(&self, reason: &str) -> Result<String, String> {
        let mut params = json!({"classification":"bug","includeLogs":true,"threadId":self.thread});
        if !reason.trim().is_empty() {
            params["reason"] = json!(reason.trim());
        }
        let result = rpc::result(self.rpc.request("feedback/upload", params)).await.map_err(|_| "Codex could not send feedback. Check the connection and try again.")?;
        result["threadId"]
            .as_str()
            .filter(|id| !id.is_empty() && id.len() <= 128 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_'))
            .map(str::to_owned)
            .ok_or("Codex did not return a feedback receipt.".into())
    }
}

/// Never open a path returned by a provider. Only a raster result embedded
/// by the app-server becomes an image, following the ACP transcript format.
pub(super) fn image(item: &Value) -> Event {
    use base64::Engine as _;
    if item["status"] == "failed" || item["status"] == "cancelled" {
        return Event::Notice { text: "Codex could not generate the image.".into() };
    }
    if let Some(data) = item["result"].as_str().filter(|s| s.len() <= 28 << 20)
        && let Ok(bytes) = base64::engine::general_purpose::STANDARD.decode(data)
    {
        let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if bytes.starts_with(&[255, 216, 255]) {
            "image/jpeg"
        } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
            "image/webp"
        } else {
            ""
        };
        if !mime.is_empty() {
            return Event::AgentImage { mime: mime.into(), data: data.to_string() };
        }
    }
    Event::Notice { text: "Codex returned no supported inline image. Check the generated file in Codex.".into() }
}

/// App approvals are specific forms, not general elicitation requests.
/// Preserve normal forms unless every required field is represented here.
fn choices(params: &Value) -> Option<Vec<PermissionOption>> {
    if params["mode"] != "form" || params["_meta"]["app_name"].as_str()?.trim().is_empty() {
        return None;
    }
    let schema = &params["requestedSchema"];
    let fields = schema["properties"].as_object()?;
    if fields.len() != 1 || schema["required"].as_array().is_some_and(|keys| keys.iter().any(|k| k != "approval")) {
        return None;
    }
    let field = fields.get("approval")?;
    let offered = |value: &str| {
        field["oneOf"].as_array().is_some_and(|values| values.iter().any(|entry| entry["const"] == value)) || field["enum"].as_array().is_some_and(|values| values.iter().any(|entry| entry == value))
    };
    if !offered("once") {
        return None;
    }
    let mut options = Vec::new();
    for (id, name, kind) in [
        ("once", "Allow once", "allow_once"),
        ("session", "Allow for this session", "allow_always"),
        ("always", "Always allow", "allow_always"),
        ("decline", "Decline", "reject_once"),
        ("cancel", "Cancel", "reject_once"),
    ] {
        if matches!(id, "always" | "session") && (!offered(id) || !params["_meta"]["persist"].as_array().is_some_and(|a| a.iter().any(|s| s == id))) {
            continue;
        }
        options.push(PermissionOption { id: id.into(), name: name.into(), kind: kind.into() });
    }
    Some(options)
}

pub(super) fn form(id: &Value, params: &Value) -> Event {
    match choices(params) {
        Some(options) => {
            Event::Permission { request: id.clone(), title: format!("{} · {}", text(&params["_meta"]["app_name"]), text(&params["message"])), options, tool: json!({"server":params["serverName"]}) }
        }
        None => Event::Question { request: id.clone(), message: text(&params["message"]), schema: params["requestedSchema"].clone() },
    }
}

pub(super) fn answer(params: &Value, answer: Value) -> Value {
    let Some(options) = choices(params) else { return answer };
    let decision = answer["outcome"]["optionId"].as_str().unwrap_or("cancel");
    if answer["outcome"]["outcome"] != "selected" || !options.iter().any(|o| o.id == decision) {
        return json!({"action":"cancel"});
    }
    match decision {
        "once" => json!({"action":"accept","content":{"approval":"once"}}),
        "session" | "always" => json!({"action":"accept","_meta":{"persist":decision},"content":{"approval":decision}}),
        "decline" => json!({"action":"decline"}),
        _ => json!({"action":"cancel"}),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn managed_requirements_constrain_start_and_resume() {
        for old in ["", "th"] {
            let (_, mut p) = super::super::open_request("/work", old);
            assert!(constrain(&mut p, &json!({"requirements":{"allowedSandboxModes":["workspace-write","read-only"]}})).unwrap());
            assert_eq!(p["sandbox"], "read-only");
            assert_eq!(p["approvalPolicy"], "on-request");
            assert!(constrain(&mut p, &json!({"requirements":{"allowedSandboxModes":[]}})).is_err());
            assert!(constrain(&mut p, &json!({"requirements":{"allowedSandboxModes":["read-only"],"allowedApprovalPolicies":["never"]}})).is_err());
        }
    }
    #[test]
    fn app_consent_never_grants_unadvertised_persistence() {
        let params = json!({"mode":"form","_meta":{"app_name":"Mail","persist":["session"]},"requestedSchema":{"properties":{"approval":{"enum":["once","session","always"]}}}});
        let select = |s: &str| answer(&params, json!({"outcome":{"outcome":"selected","optionId":s}}));
        assert_eq!(select("once"), json!({"action":"accept","content":{"approval":"once"}}));
        assert_eq!(select("session")["_meta"]["persist"], "session");
        assert_eq!(select("always"), json!({"action":"cancel"}));
        assert_eq!(select("decline"), json!({"action":"decline"}));
        assert_eq!(answer(&params, json!({"action":"accept"})), json!({"action":"cancel"}));
    }
    #[test]
    fn only_embedded_raster_images_reach_the_transcript() {
        assert!(matches!(image(&json!({"savedPath":"/private/path"})), Event::Notice { .. }));
        assert!(matches!(image(&json!({"result":"PHN2Zy8+"})), Event::Notice { .. }));
        assert!(matches!(image(&json!({"result":"iVBORw0KGgo="})), Event::AgentImage { .. }));
    }
}
