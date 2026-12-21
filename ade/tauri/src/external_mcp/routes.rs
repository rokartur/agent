//! The addresses this module answers under client access's listener, and the one rule that comes before all of
//! them: a token, a code or a sign-in crosses only an encrypted connection, or none at all.

use std::sync::Arc;

use super::access::{Access, Answer, Request};
use super::state::Shared;
use super::{oauth, page, rpc};
use crate::client_access::Response;

/// Whether `path`, without its query, is this module's.
pub fn owns(path: &str) -> bool {
    matches!(
        path,
        "/mcp"
            | "/.well-known/oauth-protected-resource"
            | "/.well-known/oauth-protected-resource/mcp"
            | "/.well-known/oauth-authorization-server"
            | "/oauth/mcp/register"
            | "/oauth/mcp/authorize"
            | "/oauth/mcp/token"
            | "/oauth/mcp/revoke"
            | "/oauth/mcp/approval"
            | "/oauth/mcp/decision"
            | "/connect-agent"
            | "/connect-agent/app.js"
            | "/connect-agent/app.css"
    )
}

pub fn handle(shared: &Arc<Shared>, access: &dyn Access, request: &Request) -> Answer {
    // A declared `http://` address inside the owner's network serves client access's own pairing page. Here it serves
    // nothing: a bearer token or an authorization code sent over it would cross that network in the clear.
    if !(access.loopback() || access.encrypted()) {
        return if request.path == "/mcp" {
            Response::error(403, "insecure_transport", "This endpoint answers over https://, or on the computer itself at http://127.0.0.1. A token is not accepted over plain http on a network.")
                .into()
        } else {
            oauth::insecure().into()
        };
    }
    oauth::sweep(shared, access);
    match request.path {
        "/mcp" => rpc::handle(shared, access, request),
        "/.well-known/oauth-protected-resource" | "/.well-known/oauth-protected-resource/mcp" => oauth::resource(access, request).into(),
        "/.well-known/oauth-authorization-server" => oauth::server(access, request).into(),
        "/oauth/mcp/register" => oauth::register(shared, access, request).into(),
        "/oauth/mcp/authorize" => oauth::authorize(shared, access, request).into(),
        "/oauth/mcp/token" => oauth::token(shared, access, request).into(),
        "/oauth/mcp/revoke" => oauth::revoke(access, request).into(),
        "/oauth/mcp/approval" => oauth::approval(shared, access, request).into(),
        "/oauth/mcp/decision" => oauth::decision(shared, access, request).into(),
        "/connect-agent" => page::consent(request).into(),
        "/connect-agent/app.js" => page::script(request).into(),
        "/connect-agent/app.css" => page::style(request).into(),
        _ => Response::error(404, "not_found", "This computer serves nothing at this address.").into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_listed_addresses_are_this_modules() {
        for path in ["/mcp", "/.well-known/oauth-protected-resource/mcp", "/oauth/mcp/token", "/connect-agent", "/connect-agent/app.js"] {
            assert!(owns(path), "{path}");
        }
        // Negative: nothing of client access's own, no prefix match, no traversal, no other case.
        for path in [
            "/",
            "/mcp/",
            "/mcp/x",
            "/MCP",
            "/client/v1/call/sessions",
            "/client/v1/x/mcp",
            "/pair",
            "/oauth/mcp",
            "/oauth/mcp/",
            "/oauth/mcp/token/x",
            "/oauth/mcp/../../client/v1/pair",
            "/connect-agent/",
            "/connect-agent/app.js.map",
            "/.well-known/openid-configuration",
            "",
        ] {
            assert!(!owns(path), "{path}");
        }
    }
}
