//! The rows of a table in text, RFC 4180 (`file-preview-csv.ts`): a quoted field keeps delimiters, doubled quotes and
//! line breaks; CRLF, LF and CR end a row.

pub const MAX_ROWS: usize = 5_000_000;
pub const MAX_COLUMNS: usize = 1024;
/// Rows between two places the index remembers.
pub const PAGE: usize = 200;

/// Where the rows of `text` are: the text itself and an offset for each page, not millions of lists. A copy of the text
/// so keeps its quoting, line breaks and the columns past the limit.
pub struct Table {
    pub text: String,
    delimiter: u8,
    starts: Vec<usize>,
    pub count: usize,
    pub columns: usize,
    /// Rows or columns past the limits are left out.
    pub truncated: bool,
    end: usize,
    max_columns: usize,
}

struct Scan {
    count: usize,
    columns: usize,
    truncated: bool,
    end: usize,
}

/// Calls `field` with each field's place and `row` with where the next row starts and how many ended.
fn scan(text: &str, delimiter: u8, max_rows: usize, max_columns: usize, mut field: impl FnMut(usize, usize), mut row: impl FnMut(usize, usize)) -> Scan {
    let bytes = text.as_bytes();
    let (mut row_start, mut field_start, mut fields, mut quoted, mut cut) = (0, 0, 0, false, false);
    let mut found = Scan { count: 0, columns: 0, truncated: false, end: 0 };
    let mut end_field = |at: usize, field_start: &mut usize, fields: &mut usize| {
        if *fields < max_columns {
            field(*field_start, at);
            *fields += 1;
        } else {
            cut = true;
        }
        *field_start = at + 1;
    };
    let mut at = 0;
    while at < bytes.len() && found.count < max_rows {
        let byte = bytes[at];
        if quoted {
            if byte == b'"' {
                if bytes.get(at + 1) == Some(&b'"') { at += 1 } else { quoted = false }
            }
        } else if byte == b'"' && at == field_start {
            quoted = true;
        } else if byte == delimiter {
            end_field(at, &mut field_start, &mut fields);
        } else if byte == b'\n' || byte == b'\r' {
            end_field(at, &mut field_start, &mut fields);
            if byte == b'\r' && bytes.get(at + 1) == Some(&b'\n') {
                at += 1;
            }
            found.count += 1;
            found.columns = found.columns.max(std::mem::take(&mut fields));
            (row_start, field_start) = (at + 1, at + 1);
            row(at + 1, found.count);
        }
        at += 1;
    }
    if row_start < bytes.len() && found.count < max_rows {
        end_field(bytes.len(), &mut field_start, &mut fields);
        found.count += 1;
        found.columns = found.columns.max(fields);
        row_start = bytes.len();
        row(bytes.len(), found.count);
    }
    found.truncated = row_start < bytes.len() || cut;
    found.end = row_start;
    found
}

impl Table {
    pub fn new(text: String, delimiter: u8) -> Table {
        Table::within(text, delimiter, MAX_ROWS, MAX_COLUMNS)
    }

    fn within(text: String, delimiter: u8, max_rows: usize, max_columns: usize) -> Table {
        let mut starts = vec![0];
        let found = scan(
            &text,
            delimiter,
            max_rows,
            max_columns,
            |_, _| {},
            |next, count| {
                if count % PAGE == 0 {
                    starts.push(next);
                }
            },
        );
        Table { text, delimiter, starts, count: found.count, columns: found.columns, truncated: found.truncated, end: found.end, max_columns }
    }

    /// The rows of a page.
    pub fn page(&self, index: usize) -> Vec<Vec<String>> {
        let Some(start) = self.starts.get(index).copied().filter(|start| *start < self.end) else { return Vec::new() };
        let text = &self.text[start..self.starts.get(index + 1).copied().unwrap_or(self.end)];
        let (rows, fields) = (std::cell::RefCell::new(Vec::new()), std::cell::RefCell::new(Vec::new()));
        scan(
            text,
            self.delimiter,
            PAGE,
            self.max_columns,
            |start, end| {
                let field = &text[start..end];
                fields.borrow_mut().push(match field.strip_prefix('"') {
                    Some(inner) => inner.strip_suffix('"').unwrap_or(inner).replace("\"\"", "\""),
                    None => field.to_string(),
                });
            },
            |_, _| rows.borrow_mut().push(fields.take()),
        );
        rows.into_inner()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(text: &str, delimiter: u8) -> (Vec<Vec<String>>, usize) {
        let table = Table::new(text.into(), delimiter);
        (table.page(0), table.columns)
    }

    #[test]
    fn quoted_fields_keep_their_delimiters_quotes_and_line_breaks() {
        let (found, columns) = rows("name,note\r\n\"Smith, J\",\"said \"\"hi\"\"\nthen left\"\nx,\n", b',');
        assert_eq!(found, [["name", "note"], ["Smith, J", "said \"hi\"\nthen left"], ["x", ""]]);
        assert_eq!(columns, 2);
    }

    #[test]
    fn the_widest_row_counts_and_a_quoted_empty_last_line_is_a_row() {
        let (found, columns) = rows("a\tb\n1\t2\t3\n", b'\t');
        assert_eq!((found[1].len(), columns), (3, 3));
        assert_eq!(rows("note\r\n\"\"", b',').0, [["note"], [""]]);
        assert_eq!(rows("a,b\rD,\n", b',').0, [["a", "b"], ["D", ""]]);
    }

    #[test]
    fn limits_are_told_and_a_distant_page_is_found_at_once() {
        let text = format!("{}last\tx\ty\n", "a\tb\tc\n".repeat(100_000));
        let table = Table::new(text.clone(), b'\t');
        assert_eq!((table.count, table.truncated), (100_001, false));
        assert_eq!(table.page(500), [["last", "x", "y"]]);
        assert!(table.page(501).is_empty());
        let short = Table::within(text.clone(), b'\t', 4, 2);
        assert_eq!((short.count, short.columns, short.truncated), (4, 2, true));
        assert_eq!(short.page(0), vec![vec!["a", "b"]; 4]);
        assert_eq!(short.text, text);
    }
}
