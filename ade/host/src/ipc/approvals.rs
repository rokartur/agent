//! A parent may see only live requests from a direct, visible child. Agent data never
//! supplies the parent-child relation, and the renderer never tells us a request id.
use super::{Agent, Arc, Event, Live, Serialize, SessionMeta, SessionState, Sessions, Store, Value, event, json, transfer};

#[derive(Clone, Serialize, specta::Type)]
pub struct ChildApproval {
    pub child: String,
    pub name: String,
    pub token: String,
    pub title: String,
    pub command: Option<String>,
    pub feedback: bool,
    pub options: Vec<event::PermissionOption>,
}

fn visible(meta: &SessionMeta, hidden: &[String]) -> bool {
    !meta.private && !meta.side && !meta.archived && meta.remote_host().is_none() && transfer::stored(meta).is_none() && !hidden.iter().any(|path| path == meta.project())
}

fn reports_to(meta: &SessionMeta, parent: &str, hidden: &[String]) -> bool {
    !parent.is_empty() && meta.id != parent && meta.parent == parent && visible(meta, hidden)
}

const CLOSED: &str = "This subagent approval is no longer available. Review the current requests.";

fn requests(state: &SessionState) -> impl Iterator<Item = (&Event, &str)> {
    state.turn.requests().iter().filter_map(|event| {
        let Event::Permission { request, .. } = event else { return None };
        state.approval_tokens.get(&request.to_string()).map(|token| (event, token.as_str()))
    })
}

pub(super) fn list(store: &Store, sessions: &Sessions, parent: &str, include_own: bool) -> Vec<ChildApproval> {
    let hidden = store.settings(None).hidden_projects;
    if !store.session(parent).is_some_and(|meta| visible(&meta, &hidden)) {
        return Vec::new();
    }
    let mut result = Vec::new();
    let live = sessions.live.lock().unwrap().clone();
    for (id, session) in live {
        let Some(meta) = store.session(&id).filter(|m| (include_own && id == parent) || reports_to(m, parent, &hidden)) else { continue };
        let Some(agent) = session.agent.lock().unwrap().clone() else { continue };
        let state = session.state.lock().unwrap();
        for (event, token) in requests(&state) {
            let Event::Permission { title, options, tool, .. } = event else { continue };
            let feedback = state.turn.requests().len() == 1 && rejection(&agent, event).is_some();
            if id == parent && !feedback {
                continue;
            }
            result.push(ChildApproval {
                feedback,
                child: id.clone(),
                name: ade_core::sidebar::title(&meta),
                token: token.to_owned(),
                title: title.clone(),
                command: tool["rawInput"]["command"].as_str().map(str::to_owned),
                options: options.clone(),
            });
        }
    }
    result.sort_by(|a, b| a.child.cmp(&b.child));
    result
}

fn rejection(agent: &Agent, event: &Event) -> Option<String> {
    let Agent::Acp(acp) = agent else { return None };
    let Event::Permission { request, options, .. } = event else { return None };
    if !acp.supports_feedback(request) {
        return None;
    }
    options.iter().find(|o| o.kind == "reject_once" && !o.id.is_empty() && o.id != "cancel").map(|o| o.id.clone())
}

pub(super) fn reserve_feedback(store: &Store, sessions: &Sessions, parent: &str, child: &str, token: &str) -> Result<Reserved, String> {
    let hidden = store.settings(None).hidden_projects;
    if !store.session(parent).is_some_and(|meta| visible(&meta, &hidden)) || (parent != child && !store.session(child).is_some_and(|meta| reports_to(&meta, parent, &hidden))) {
        return Err(CLOSED.into());
    }
    let live = sessions.live.lock().unwrap().get(child).cloned().ok_or(CLOSED)?;
    let agent = live.agent.lock().unwrap().clone().ok_or(CLOSED)?;
    let (request, answer) = {
        let mut state = live.state.lock().unwrap();
        let [open] = state.turn.requests() else { return Err(CLOSED.into()) };
        let option = rejection(&agent, open).ok_or("Claude cannot receive feedback for this request.")?;
        reserve_request(&mut state, token, option)?
    };
    Ok((live, agent, request, answer))
}

fn reserve_request(state: &mut SessionState, token: &str, option: String) -> Result<(Value, Value), String> {
    let request = requests(state)
        .find_map(|(event, stamp)| match event {
            Event::Permission { request, .. } if stamp == token => Some(request.clone()),
            _ => None,
        })
        .ok_or(CLOSED)?;
    let answer = json!({"outcome":{"outcome":"selected","optionId":option}});
    state.start_answer(&request, &answer)?;
    Ok((request, answer))
}

type Reserved = (Arc<Live>, Arc<Agent>, Value, Value);
pub(super) fn reserve(store: &Store, sessions: &Sessions, parent: &str, child: &str, token: &str, option: String) -> Result<Reserved, String> {
    let hidden = store.settings(None).hidden_projects;
    if !store.session(parent).is_some_and(|meta| visible(&meta, &hidden)) || !store.session(child).is_some_and(|meta| reports_to(&meta, parent, &hidden)) {
        return Err(CLOSED.into());
    }
    let live = sessions.live.lock().unwrap().get(child).cloned().ok_or(CLOSED)?;
    let agent = live.agent.lock().unwrap().clone().ok_or(CLOSED)?;
    let (request, answer) = reserve_request(&mut live.state.lock().unwrap(), token, option)?;
    Ok((live, agent, request, answer))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_a_direct_visible_child_reports_permissions() {
        let meta = SessionMeta { id: "c".into(), parent: "p".into(), cwd: "/x".into(), ..Default::default() };
        assert!(reports_to(&meta, "p", &[]));
        assert!(!reports_to(&meta, "other", &[]));
        assert!(!reports_to(&meta, "p", &["/x".into()]));
        for child in
            [SessionMeta { side: true, ..meta.clone() }, SessionMeta { private: true, ..meta.clone() }, SessionMeta { archived: true, ..meta.clone() }, SessionMeta { id: "p".into(), ..meta.clone() }]
        {
            assert!(!reports_to(&child, "p", &[]));
        }
    }
    #[test]
    fn equal_rpc_ids_are_isolated_across_children_retries_and_replays() {
        let prompt = |s: &mut SessionState| {
            let mut records =
                [Event::TurnStart, Event::Permission { request: json!(1), title: "Test".into(), tool: Value::Null, options: vec![event::PermissionOption { id: "one".into(), ..Default::default() }] }]
                    .map(|event| event::Record { seq: 1, at: 1, event });
            s.apply(&mut records, false);
            requests(s).next().unwrap().1.to_owned()
        };
        let mut a = SessionState::default();
        let mut b = SessionState::default();
        let ta = prompt(&mut a);
        let tb = prompt(&mut b);
        assert!(reserve_request(&mut b, &ta, "one".into()).is_err());
        assert!(reserve_request(&mut a, &ta, "always".into()).is_err());
        assert!(reserve_request(&mut a, &ta, "one".into()).is_ok());
        assert!(reserve_request(&mut a, &ta, "one".into()).is_err());
        assert!(reserve_request(&mut b, &tb, "one".into()).is_ok());
        a.apply(&mut [event::Record { seq: 2, at: 2, event: Event::Replay }], false);
        let fresh = prompt(&mut a);
        assert!(reserve_request(&mut a, &ta, "one".into()).is_err());
        assert!(reserve_request(&mut a, &fresh, "one".into()).is_ok());
    }
}
