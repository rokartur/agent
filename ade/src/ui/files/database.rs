//! A SQLite database as pages of its tables, from a copy in memory that is only read (`file-database.ts`). There is no
//! way to run a query of one's own, and a blob is only counted.

// Limits as in T3 Code Nightly 6517's BinaryViewer (MIT, web/public/licenses/t3-code-MIT.txt).

use std::time::{Duration, Instant};

use rusqlite::{Connection, MAIN_DB, params, types::ValueRef};

use super::xml::Refusal;

pub const MAX_BYTES: u64 = 50 << 20;
pub const PAGE: u64 = 50;
const UNREADABLE: Refusal = "This file is not a readable SQLite database.";
const UNAVAILABLE: Refusal = "This table is unavailable.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Table {
    pub name: String,
    pub count: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    pub table: usize,
    pub page: u64,
    pub columns: Vec<String>,
    pub rows: Vec<Vec<String>>,
}

pub struct Database {
    db: Connection,
    pub tables: Vec<Table>,
}

fn quoted(name: &str) -> Result<String, Refusal> {
    if name.len() > 512 || name.contains('\0') {
        return Err("This database has unsupported table or column names.");
    }
    Ok(format!("\"{}\"", name.replace('"', "\"\"")))
}

impl Database {
    pub fn open(mut bytes: Vec<u8>) -> Result<Database, Refusal> {
        if bytes.len() as u64 > MAX_BYTES {
            return Err("This database is over 50 MiB. Open it in another app.");
        }
        if bytes.len() < 100 || !bytes.starts_with(b"SQLite format 3\0") {
            return Err(UNREADABLE);
        }
        // One in WAL mode asks for the files next to it; the copy reads as one without them, as sql.js did.
        bytes[18..20].fill(1);
        let read = || {
            let mut db = Connection::open_in_memory()?;
            db.deserialize_read_exact(MAIN_DB, &bytes[..], bytes.len(), true)?;
            db.execute_batch("PRAGMA trusted_schema=OFF; PRAGMA temp_store=MEMORY; PRAGMA cache_size=-2048; PRAGMA query_only=ON;")?;
            Ok::<_, rusqlite::Error>(db)
        };
        let db = read().map_err(|_| UNREADABLE)?;
        let mut database = Database { db, tables: Vec::new() };
        database.limit()?;
        database.tables = database.list()?;
        Ok(database)
    }

    /// A table made to be slow stops after a while.
    fn limit(&mut self) -> Result<(), Refusal> {
        let until = Instant::now() + Duration::from_secs(15);
        self.db.progress_handler(10_000, Some(move || Instant::now() > until)).map_err(|_| UNREADABLE)
    }

    fn list(&self) -> Result<Vec<Table>, Refusal> {
        // SQLite tells views, virtual tables and the tables behind them apart; the text of the schema does not.
        let names = || {
            let mut list = self.db.prepare("PRAGMA main.table_list")?;
            let rows = list.query_map([], |row| Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?, row.get::<_, String>(2)?)))?;
            rows.take(1025).collect::<rusqlite::Result<Vec<_>>>()
        };
        let names = names().map_err(|_| UNREADABLE)?;
        if names.len() > 1024 {
            return Err("This database has too many schema entries.");
        }
        let mut tables = Vec::new();
        for (schema, name, kind) in names {
            if schema != "main" || kind != "table" || name.get(..7).is_some_and(|start| start.eq_ignore_ascii_case("sqlite_")) {
                continue;
            }
            if tables.len() >= 100 {
                return Err("This database has more than 100 tables.");
            }
            let count: i64 = self.db.query_row(&format!("SELECT count(*) FROM main.{}", quoted(&name)?), [], |row| row.get(0)).map_err(|_| UNREADABLE)?;
            tables.push(Table { name, count: count.try_into().map_err(|_| UNAVAILABLE)? });
        }
        tables.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(tables)
    }

    pub fn page(&mut self, table: usize, page: u64) -> Result<Rows, Refusal> {
        self.limit()?;
        let entry = self.tables.get(table).filter(|entry| page.saturating_mul(PAGE) < entry.count.max(1)).ok_or("This page is unavailable.")?;
        let source = quoted(&entry.name)?;
        let columns = || {
            let mut info = self.db.prepare(&format!("PRAGMA main.table_xinfo({source})"))?;
            // 1 is a hidden column; 2 and 3 are computed ones, which show.
            let rows = info.query_map([], |row| Ok((row.get::<_, String>(1)?, row.get::<_, i64>(6)?)))?;
            rows.filter(|row| !matches!(row, Ok((_, 1)))).take(50).map(|row| Ok(row?.0)).collect::<rusqlite::Result<Vec<_>>>()
        };
        let columns = columns().map_err(|_| UNREADABLE)?;
        if columns.is_empty() {
            return Err(UNAVAILABLE);
        }
        // Cut before it leaves SQLite: no cell brings a blob or a book.
        let field = |name: &String| {
            let name = quoted(name)?;
            Ok(format!("CASE WHEN typeof({name})='blob' THEN '[blob: '||length({name})||CASE length({name}) WHEN 1 THEN ' byte]' ELSE ' bytes]' END ELSE substr(CAST({name} AS TEXT),1,1024) END"))
        };
        let fields = columns.iter().map(field).collect::<Result<Vec<_>, Refusal>>()?.join(",");
        let rows = || {
            let mut rows = self.db.prepare(&format!("SELECT {fields} FROM main.{source} LIMIT ? OFFSET ?"))?;
            let rows = rows.query_map(params![PAGE as i64, (page * PAGE) as i64], |row| {
                (0..columns.len())
                    .map(|at| {
                        Ok(match row.get_ref(at)? {
                            ValueRef::Text(text) => String::from_utf8_lossy(text).into_owned(),
                            _ => "NULL".into(),
                        })
                    })
                    .collect()
            })?;
            rows.collect::<rusqlite::Result<Vec<Vec<String>>>>()
        };
        let rows = rows().map_err(|_| UNREADABLE)?;
        Ok(Rows { table, page, columns, rows })
    }
}
