//! Firefox's cookies, and Zen's: `moz_cookies` in cookies.sqlite, unencrypted.

use std::path::Path;

use super::{BrowserImportFailure, Jar, Row, SameSite, open, read_rows, unreadable};

/// `schema` is Firefox's version of the table. In versions 10 to 14 a cookie that did not say reads as Lax, and what it
/// said is in a column of its own; the rows of version 9 and older that nobody wrote since hold no answer.
fn same_site(value: Option<i64>, raw: Option<i64>) -> SameSite {
    match (value, raw) {
        (Some(1), Some(0)) => SameSite::Unspecified,
        (Some(0), _) => SameSite::None,
        (Some(1), _) => SameSite::Lax,
        (Some(2), _) => SameSite::Strict,
        _ => SameSite::Unspecified,
    }
}

pub(super) fn read(store: &Path, root: &Path, now: i64) -> Result<Jar, BrowserImportFailure> {
    let database = open(store, root)?;
    let connection = &database.connection;
    let schema: i64 = connection.query_row("pragma user_version", [], |row| row.get(0)).map_err(unreadable)?;
    let raw = if (10..=14).contains(&schema) { "rawSameSite" } else { "null" };
    let query = format!("select host, name, value, path, expiry, isSecure, isHttpOnly, sameSite, {raw}, originAttributes from moz_cookies");
    read_rows(connection, &query, |row, jar| {
        let host: String = row.get(0)?;
        // A container's cookie, or one that counts only under another site: a profile of Agent's has neither, and as a
        // plain cookie it would sign the user in where they are not.
        if !row.get::<_, String>(9)?.is_empty() {
            jar.skip(&host);
            return Ok(());
        }
        let expiry: i64 = row.get(4)?;
        // In milliseconds since version 16.
        let expires = (expiry > 0).then_some(if schema >= 16 { expiry / 1000 } else { expiry });
        let same_site = same_site(row.get(7)?, row.get(8)?);
        jar.take(Row { host, name: row.get(1)?, path: row.get(3)?, secure: row.get(5)?, http_only: row.get(6)?, same_site, expires }, row.get(2)?, now);
        Ok(())
    })
}
