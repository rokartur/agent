//! Which route a link takes (HOST-05): every route is tried, the preferred one half a second ahead, and the first to
//! answer as the linked computer wins, as T3 Code's connection driver does. A route that does not answer is passed
//! over without a word; only when none does is the link unreachable.

use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;

/// How long the saved first route is tried alone.
pub const HEAD_START: Duration = Duration::from_millis(500);
/// How long a route may take to answer the check.
pub const CHECK_TIMEOUT: Duration = Duration::from_millis(2500);

/// What trying one route found.
pub type Tried<T> = Result<T, String>;

/// Tries one route, on a thread of its own.
pub type Check<T> = Arc<dyn Fn(&str) -> Tried<T> + Send + Sync>;

/// The first route of `routes` for which `check` succeeds, with what it returned; otherwise what each route said, in
/// the order given. The first route starts `head_start` before the others. Checks still running when one wins are
/// left to finish on their own threads; their answers are dropped.
pub fn race<T: Send + 'static>(routes: &[String], head_start: Duration, check: Check<T>) -> Result<(String, T), Vec<(String, String)>> {
    if routes.is_empty() {
        return Err(Vec::new());
    }
    let (found, results) = mpsc::channel::<(usize, Tried<T>)>();
    let spawn = |at: usize, found: mpsc::Sender<(usize, Tried<T>)>| {
        let (check, route) = (check.clone(), routes[at].clone());
        std::thread::Builder::new()
            .name("linked-hosts-route".into())
            .spawn(move || {
                let _ = found.send((at, check(&route)));
            })
            .is_ok()
    };
    let mut failures: Vec<Option<String>> = vec![None; routes.len()];
    if !spawn(0, found.clone()) {
        failures[0] = Some("could not be tried".into());
    }
    if routes.len() > 1 {
        match results.recv_timeout(head_start) {
            Ok((at, Ok(value))) => return Ok((routes[at].clone(), value)),
            Ok((at, Err(reason))) => failures[at] = Some(reason),
            Err(_) => {}
        }
        for (at, failure) in failures.iter_mut().enumerate().skip(1) {
            if !spawn(at, found.clone()) {
                *failure = Some("could not be tried".into());
            }
        }
    }
    // The channel ends once every check has answered, however it ended.
    drop(found);
    for (at, result) in results.iter() {
        match result {
            Ok(value) => return Ok((routes[at].clone(), value)),
            Err(reason) => failures[at] = Some(reason),
        }
    }
    Err(routes.iter().cloned().zip(failures.into_iter().map(|failure| failure.unwrap_or_else(|| "did not answer".into()))).collect())
}
