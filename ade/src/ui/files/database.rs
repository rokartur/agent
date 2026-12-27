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

#[cfg(test)]
pub mod tests {
    use super::*;

    pub fn made(sql: &str) -> Vec<u8> {
        let mut db = Connection::open_in_memory().unwrap();
        db.execute_batch(sql).unwrap();
        db.serialize(MAIN_DB).unwrap().to_vec()
    }

    pub const SHOP: &str = "CREATE TABLE stock (item INTEGER, shelf INTEGER, amount INTEGER) ;
        INSERT INTO stock VALUES (10, 3, 7);
        CREATE TABLE orders (id INTEGER PRIMARY KEY, note TEXT, photo BLOB, missing TEXT, doubled INTEGER GENERATED ALWAYS AS (id * 2) VIRTUAL);
        WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 53) INSERT INTO orders (id, note, photo) SELECT i, 'Example ' || i, zeroblob(i) FROM n;";

    #[test]
    fn a_page_reads_only_its_table() {
        let mut db = Database::open(made(SHOP)).unwrap();
        assert_eq!(db.tables, [("orders", 53), ("stock", 1)].map(|(name, count)| Table { name: name.into(), count }));
        let rows = db.page(0, 0).unwrap();
        assert_eq!(rows.columns, ["id", "note", "photo", "missing", "doubled"]);
        assert_eq!((rows.rows.len(), &rows.rows[0]), (50, &["1", "Example 1", "[blob: 1 byte]", "NULL", "2"].map(String::from).to_vec()));
        assert_eq!(db.page(0, 1).unwrap().rows.last().unwrap(), &["53", "Example 53", "[blob: 53 bytes]", "NULL", "106"]);
        assert_eq!(db.page(1, 0).unwrap().rows, [["10", "3", "7"]]);
        for (table, page) in [(2, 0), (1, 1), (0, 2), (0, u64::MAX)] {
            assert!(db.page(table, page).is_err());
        }
        // One in WAL mode opens as well.
        let mut wal = made(SHOP);
        wal[18..20].fill(2);
        assert_eq!(Database::open(wal).unwrap().tables.len(), 2);
    }

    #[test]
    fn views_and_virtual_tables_stay_out_and_quoted_names_work() {
        let mut db = Database::open(made(
            r#"CREATE VIRTUAL TABLE search USING fts5(note); INSERT INTO search VALUES('sample'); CREATE VIEW audit AS SELECT * FROM search;
            CREATE TABLE "two ""quotes""" ("field ""one""" TEXT); INSERT INTO "two ""quotes""" VALUES ('sample text'); CREATE TABLE empty (k TEXT);"#,
        ))
        .unwrap();
        assert_eq!(db.tables, [("empty", 0), ("two \"quotes\"", 1)].map(|(name, count)| Table { name: name.into(), count }));
        assert!(db.page(0, 0).unwrap().rows.is_empty());
        let rows = db.page(1, 0).unwrap();
        assert_eq!((rows.columns, rows.rows), (vec!["field \"one\"".to_string()], vec![vec!["sample text".to_string()]]));
    }

    #[test]
    fn fifty_columns_and_the_start_of_a_text_are_all_that_leaves() {
        let fields: String = (0..51).map(|at| format!(", f{at} TEXT")).collect();
        let sql = format!("CREATE TABLE wide (note TEXT, photo BLOB{fields}); INSERT INTO wide(note, photo) VALUES ('{}', zeroblob(1200000));", "x".repeat(9000));
        let rows = Database::open(made(&sql)).unwrap().page(0, 0).unwrap();
        assert_eq!((rows.columns.len(), rows.rows[0].len(), rows.rows[0][0].len(), rows.rows[0][1].as_str()), (50, 50, 1024, "[blob: 1200000 bytes]"));
    }

    #[test]
    fn other_files_and_too_many_tables_are_refused() {
        assert_eq!(Database::open(vec![0; 2048]).err(), Some(UNREADABLE));
        assert!(Database::open(vec![0; MAX_BYTES as usize + 1]).err().unwrap().contains("50 MiB"));
        let many: String = (0..101).map(|at| format!("CREATE TABLE t{at} (id INTEGER);")).collect();
        assert!(Database::open(made(&many)).err().unwrap().contains("100 tables"));
        let mut broken = made(SHOP);
        broken[4096..].fill(0x55);
        assert!(Database::open(broken).is_err());
    }
}
