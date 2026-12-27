//! What `sqlite3` is asked, and how its answers read.

use std::path::{Path, PathBuf};
use std::time::Duration;

use maia_base::Sockets;
use maia_base::tool::{Answer, NOWHERE, Tools};
use maia_base::work::Cancel;
use maia_base::{paths, uri};

use super::{Entry, Kind, MOST_ENTRIES, ROWS, Unreadable};
use crate::sys::NOTHING;
use crate::table::{Table, Titles};

/// Letters read of one cell. A cell may hold a whole film.
const MOST_LETTERS: usize = 2000;
/// Columns read of a table.
const MOST_COLUMNS: usize = 1000;
/// What one answer may take.
const MOST_OUTPUT: usize = 16 << 20;

const ENTRIES: &str = "SELECT type, name FROM sqlite_master \
    WHERE type IN ('table', 'view') AND name NOT LIKE 'sqlite\\_%' ESCAPE '\\' \
    ORDER BY type, name";

/// A database, and the program that reads it.
#[derive(Clone)]
pub(super) struct Reader {
    tools: Tools,
    address: String,
    /// The program can be kept from loading code, attaching files and the like. A view of the
    /// file's could make it do so, thus without this they are not touched.
    is_safe: bool,
    cancel: Cancel,
}

impl Reader {
    /// `None` when there is no `sqlite3`.
    pub(super) fn new(path: &Path, tools: &Tools, cancel: &Cancel) -> Option<Self> {
        let version = tools.tool("sqlite3").ok()?.arg("-version");
        let answer = version.timeout(Duration::from_secs(5)).cancel(cancel).run();
        let is_safe = answer.is_ok_and(|answer| has_safe_mode(&answer.text()));
        Some(Self {
            tools: tools.clone(),
            address: address(path)?,
            is_safe,
            cancel: cancel.clone(),
        })
    }

    /// Another reader of the same database, which can be told to stop alone.
    pub(super) fn with_cancel(&self, cancel: Cancel) -> Self {
        let mut reader = self.clone();
        reader.cancel = cancel;
        reader
    }

    fn ask(&self, question: &str, seconds: u64) -> Option<String> {
        let mut tool = self.tools.tool("sqlite3").ok()?;
        // No settings of the person's own, which could do anything.
        tool = tool.args(["-readonly", "-batch", "-bail", "-init", NOTHING, "-csv"]);
        if self.is_safe {
            tool = tool.arg("-safe");
        }
        let answer = tool
            .args(["-noheader", &self.address, question])
            .confined(NOWHERE, Sockets::None)
            .timeout(Duration::from_secs(seconds))
            .most_output(MOST_OUTPUT)
            .cancel(&self.cancel)
            .run();
        answer.ok().filter(Answer::ok).map(|answer| answer.text())
    }

    /// The tables, then the views.
    pub(super) fn entries(&self) -> Result<Vec<Entry>, Unreadable> {
        let question = format!("{ENTRIES} LIMIT {MOST_ENTRIES};");
        let answer = self.ask(&question, 10).ok_or(Unreadable::Database)?;
        let listed = Table::split(answer, b',', Titles::None, false);
        let entry = |row| Entry {
            name: listed.cell(row, 1).to_owned(),
            kind: match listed.cell(row, 0) {
                "view" => Kind::View,
                _ => Kind::Table,
            },
            rows: None,
        };
        let entries = (0..listed.rows()).map(entry);
        Ok(entries
            .filter(|entry| self.is_safe || entry.kind == Kind::Table)
            .collect())
    }

    pub(super) fn count(&self, entry: &Entry) -> Option<u64> {
        // A view may be anything, also something without end.
        let seconds = match entry.kind {
            Kind::Table => 8,
            Kind::View => 3,
        };
        let question = format!("SELECT count(*) FROM {};", quoted(&entry.name));
        self.ask(&question, seconds)?.trim().parse().ok()
    }

    /// The first rows of a table.
    pub(super) fn rows(&self, name: &str) -> Result<Table, Unreadable> {
        let text = name.replace('\'', "''");
        let question =
            format!("SELECT name FROM pragma_table_info('{text}') LIMIT {MOST_COLUMNS};");
        let columns = self.ask(&question, 5).ok_or(Unreadable::Table)?;
        let columns = Table::split(columns, b',', Titles::None, false);
        let columns: Vec<_> = (0..columns.rows())
            .map(|row| columns.cell(row, 0))
            .collect();
        let answer = self.ask(&first_rows(name, &columns), 15);
        // The titles are written here, as the program has none for a table without rows.
        let titles: Vec<_> = columns.iter().map(|column| quoted(column)).collect();
        let text = titles.join(",") + "\n" + &answer.ok_or(Unreadable::Table)?;
        Ok(Table::split(text, b',', Titles::First, false).first(ROWS))
    }
}

/// The version of the program is the first word it says; that of the format follows.
fn has_safe_mode(answer: &str) -> bool {
    let mut parts = answer
        .split('.')
        .map(|part| part.parse::<u32>().unwrap_or(0));
    (parts.next(), parts.next()) >= (Some(3), Some(37))
}

/// The database as an address that says to change nothing: not even a lock is put on it, and no
/// journal made beside it.
fn address(path: &Path) -> Option<String> {
    let path: PathBuf = paths::whole(path).ok()?;
    Some(format!("{}?mode=ro&immutable=1", uri::from_path(&path)))
}

/// A name, whatever is in it.
fn quoted(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

/// Asks for the first rows, and one more to know whether there are more. Blobs come as their size,
/// NULL as the word, and long text cut.
fn first_rows(name: &str, columns: &[&str]) -> String {
    let column = |column: &&str| {
        let column = quoted(column);
        format!(
            "CASE typeof({column}) WHEN 'null' THEN 'NULL' \
             WHEN 'blob' THEN '<' || length({column}) || ' bytes>' \
             WHEN 'text' THEN substr({column}, 1, {MOST_LETTERS}) ELSE {column} END"
        )
    };
    let columns: Vec<_> = columns.iter().map(column).collect();
    let columns = if columns.is_empty() {
        "*".to_owned()
    } else {
        columns.join(", ")
    };
    format!("SELECT {columns} FROM {} LIMIT {};", quoted(name), ROWS + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_addresses_are_read() {
        assert!(has_safe_mode(
            "3.50.6 2025-09-22 18:50:24 9cc55437 (64-bit)"
        ));
        assert!(has_safe_mode("3.37.0") && has_safe_mode("4.0"));
        assert!(!has_safe_mode("3.36.1") && !has_safe_mode("") && !has_safe_mode("sqlite"));
        let address = address(&std::env::temp_dir().join("a b").join("c?d#e.db")).unwrap();
        assert!(address.starts_with("file:///"), "{address}");
        let end = "/a%20b/c%3Fd%23e.db?mode=ro&immutable=1";
        assert!(address.ends_with(end), "{address}");
        assert_eq!(quoted("odd \"name\""), "\"odd \"\"name\"\"\"");
    }
}
