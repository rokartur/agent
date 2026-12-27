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

#[cfg(test)]
mod tests {
    use super::super::tests::{LATER, NOW, folder, made, shown};
    use super::*;

    fn read_of(schema: i64, rows: &[&str]) -> Result<Jar, BrowserImportFailure> {
        let home = folder();
        let store = home.path().join("cookies.sqlite");
        let raw = if (10..=14).contains(&schema) { ", rawSameSite integer" } else { "" };
        let rows: String = rows.iter().map(|row| format!("insert into moz_cookies values ({row});")).collect();
        made(
            &store,
            &format!(
                "create table moz_cookies (host text, name text, value text, path text, expiry integer, isSecure integer, isHttpOnly integer, sameSite integer, originAttributes text{raw}); pragma user_version = {schema}; {rows}"
            ),
        );
        read(&store, home.path(), NOW)
    }

    #[test]
    fn a_cookie_keeps_its_parts_and_a_partitioned_or_a_containers_one_stays_behind() {
        let ms = LATER * 1000 + 999;
        let jar = read_of(
            17,
            &[
                &format!("'.example.test', 'sid', 'made-up', '/', {ms}, 1, 1, 2, ''"),
                "'www.example.test', 'plain', '', '/a', 0, 0, 0, 0, ''",
                &format!("'.example.test', 'old', 'gone', '/', {}, 1, 1, 0, ''", (NOW - 1) * 1000),
                &format!("'.embed.test', 'part', 'left', '/', {ms}, 1, 1, 0, '^partitionKey=%28https%2Ctop.test%29'"),
                &format!("'work.test', 'box', 'left', '/', {ms}, 1, 1, 0, '^userContextId=2'"),
            ],
        )
        .unwrap_or_else(|reason| panic!("{reason:?}"));
        assert_eq!(
            shown(&jar),
            [
                format!("https://example.test/ .example.test sid=made-up / secure=true http=true Strict Some({LATER})"),
                "http://www.example.test/a - plain= /a secure=false http=false Unspecified None".into(),
            ]
        );
        assert_eq!(jar.skipped, ["embed.test", "work.test"]);
    }

    #[test]
    fn an_older_table_counts_in_seconds_and_says_apart_what_the_cookie_declared() {
        let jar = read_of(
            12,
            &[
                &format!("'a.test', 'undeclared', '1', '/', {LATER}, 1, 0, 1, '', 0"),
                &format!("'a.test', 'lax', '1', '/', {LATER}, 1, 0, 1, '', 1"),
                &format!("'a.test', 'unknown', '1', '/', {LATER}, 1, 0, null, '', null"),
                &format!("'a.test', 'none', '1', '/', {LATER}, 1, 0, 0, '', 0"),
            ],
        )
        .unwrap_or_else(|reason| panic!("{reason:?}"));
        let said: Vec<_> = jar.cookies.iter().map(|cookie| (cookie.name.as_str(), cookie.same_site, cookie.expires)).collect();
        assert_eq!(
            said,
            [("undeclared", SameSite::Unspecified, Some(LATER)), ("lax", SameSite::Lax, Some(LATER)), ("unknown", SameSite::Unspecified, Some(LATER)), ("none", SameSite::None, Some(LATER))]
        );
    }

    #[test]
    fn a_cookie_whose_text_cannot_be_read_stays_behind_alone() {
        let odd = |host: &str, name: &str, value: &str, path: &str| format!("{host}, {name}, {value}, {path}, 0, 0, 0, 0, ''");
        // What a site sent in another encoding, in each of the parts.
        let bytes = "cast(x'636166e9' as text)";
        let jar = read_of(
            17,
            &[
                &odd("'name.test'", bytes, "'1'", "'/'"),
                &odd("'value.test'", "'sid'", bytes, "'/'"),
                &odd("'path.test'", "'sid'", "'1'", bytes),
                &odd(bytes, "'sid'", "'1'", "'/'"),
                &odd("'good.test'", "'sid'", "'made-up'", "'/'"),
            ],
        )
        .unwrap_or_else(|reason| panic!("{reason:?}"));
        assert_eq!(shown(&jar), ["http://good.test/ - sid=made-up / secure=false http=false Unspecified None"]);
        assert_eq!(jar.skipped, ["name.test", "value.test", "path.test", "caf\u{fffd}"]);
    }

    #[test]
    fn a_file_that_is_no_database_of_cookies_is_said_to_be_unreadable() {
        let home = folder();
        let store = home.path().join("cookies.sqlite");
        std::fs::write(&store, "not a database, and long enough to be looked at as one".repeat(40)).unwrap();
        assert_eq!(read(&store, home.path(), NOW).err(), Some(BrowserImportFailure::ReadFailed));
        std::fs::remove_file(&store).unwrap();
        made(&store, "create table other (a)");
        assert_eq!(read(&store, home.path(), NOW).err(), Some(BrowserImportFailure::ReadFailed));
    }
}
