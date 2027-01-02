// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room pure-Rust SQLite-compatible table engine with optional line-based file persistence.

use anyhow::{bail, Context, Result};
use std::collections::{BTreeMap, HashMap};
use std::fs;
use std::path::Path;

#[derive(Debug, Clone, Default)]
struct Table {
    columns: Vec<String>,
    rows: Vec<Vec<String>>,
}

#[derive(Debug, Default)]
struct Database {
    path: String,
    tables: BTreeMap<String, Table>,
}

#[derive(Debug, Default)]
pub struct SqliteEngine {
    dbs: HashMap<u64, Database>,
    next_handle: u64,
}

impl SqliteEngine {
    pub fn new() -> Self {
        Self {
            dbs: HashMap::new(),
            next_handle: 1,
        }
    }

    pub fn open(&mut self, path: &str) -> u64 {
        let handle = self.next_handle.max(1);
        self.next_handle = handle + 1;
        let tables = if path != ":memory:" && Path::new(path).exists() {
            load_db_file(path).unwrap_or_default()
        } else {
            BTreeMap::new()
        };
        self.dbs.insert(
            handle,
            Database {
                path: path.to_string(),
                tables,
            },
        );
        handle
    }

    pub fn exec(&mut self, db: u64, sql: &str) -> Result<Vec<Vec<String>>> {
        let database = self
            .dbs
            .get_mut(&db)
            .ok_or_else(|| anyhow::anyhow!("invalid database handle: {db}"))?;

        let mut last_rows = Vec::new();
        let mut modified = false;

        for stmt in split_statements(sql) {
            let trimmed = stmt.trim();
            if trimmed.is_empty() {
                continue;
            }
            let upper = trimmed.to_ascii_uppercase();
            if upper.starts_with("CREATE TABLE") {
                exec_create_table(database, trimmed)?;
                modified = true;
                last_rows.clear();
            } else if upper.starts_with("INSERT INTO") {
                exec_insert_into(database, trimmed)?;
                modified = true;
                last_rows.clear();
            } else if upper.starts_with("SELECT ") {
                last_rows = exec_select(database, trimmed)?;
            } else if upper.starts_with("DELETE FROM") {
                exec_delete(database, trimmed)?;
                modified = true;
                last_rows.clear();
            } else {
                bail!("unsupported SQL statement: {trimmed}");
            }
        }

        if modified && database.path != ":memory:" {
            persist_db_file(&database.path, &database.tables)?;
        }

        Ok(last_rows)
    }

    pub fn close(&mut self, db: u64) -> i32 {
        let Some(database) = self.dbs.remove(&db) else {
            return -1;
        };
        if database.path != ":memory:" && persist_db_file(&database.path, &database.tables).is_err()
        {
            return -1;
        }
        0
    }
}

fn exec_create_table(db: &mut Database, stmt: &str) -> Result<()> {
    let after_kw = stmt["CREATE TABLE".len()..].trim();
    let after_exists = if let Some(rest) = strip_prefix_ascii_ci(after_kw, "IF NOT EXISTS") {
        rest.trim()
    } else {
        after_kw
    };
    let open_paren = after_exists
        .find('(')
        .ok_or_else(|| anyhow::anyhow!("CREATE TABLE missing '(': {stmt}"))?;
    let close_paren = after_exists
        .rfind(')')
        .ok_or_else(|| anyhow::anyhow!("CREATE TABLE missing ')': {stmt}"))?;
    if close_paren <= open_paren {
        bail!("CREATE TABLE malformed column list: {stmt}");
    }
    let table_name = unquote_ident(after_exists[..open_paren].trim()).to_ascii_lowercase();
    if table_name.is_empty() {
        bail!("CREATE TABLE missing table name: {stmt}");
    }
    let cols_raw = &after_exists[open_paren + 1..close_paren];
    let columns: Vec<String> = cols_raw
        .split(',')
        .filter_map(|part| {
            let first = part.trim().split_whitespace().next()?;
            let name = unquote_ident(first).to_ascii_lowercase();
            if name.is_empty() {
                None
            } else {
                Some(name)
            }
        })
        .collect();
    if columns.is_empty() {
        bail!("CREATE TABLE has no columns: {stmt}");
    }
    db.tables.entry(table_name).or_insert(Table {
        columns,
        rows: Vec::new(),
    });
    Ok(())
}

fn exec_insert_into(db: &mut Database, stmt: &str) -> Result<()> {
    let after_kw = stmt["INSERT INTO".len()..].trim();
    let values_idx = find_kw_outside_quotes(after_kw, "VALUES")
        .ok_or_else(|| anyhow::anyhow!("INSERT INTO missing VALUES: {stmt}"))?;
    let table_spec = after_kw[..values_idx].trim();
    let table_name = match table_spec.find('(') {
        Some(idx) => unquote_ident(table_spec[..idx].trim()),
        None => unquote_ident(table_spec),
    }
    .to_ascii_lowercase();

    let after_values = after_kw[values_idx + "VALUES".len()..].trim();
    let open_paren = after_values
        .find('(')
        .ok_or_else(|| anyhow::anyhow!("INSERT INTO VALUES missing '(': {stmt}"))?;
    let close_paren = after_values
        .rfind(')')
        .ok_or_else(|| anyhow::anyhow!("INSERT INTO VALUES missing ')': {stmt}"))?;
    if close_paren <= open_paren {
        bail!("INSERT INTO malformed values tuple: {stmt}");
    }
    let values = parse_value_list(&after_values[open_paren + 1..close_paren]);

    let table = db
        .tables
        .get_mut(&table_name)
        .ok_or_else(|| anyhow::anyhow!("no such table: {table_name}"))?;
    table.rows.push(values);
    Ok(())
}

fn exec_select(db: &Database, stmt: &str) -> Result<Vec<Vec<String>>> {
    let from_idx = find_kw_outside_quotes(stmt, "FROM")
        .ok_or_else(|| anyhow::anyhow!("SELECT missing FROM: {stmt}"))?;
    let after_from = stmt[from_idx + "FROM".len()..].trim();
    let (table_part, where_clause) = split_where(after_from);
    let table_name = unquote_ident(table_part.trim()).to_ascii_lowercase();
    let table = db
        .tables
        .get(&table_name)
        .ok_or_else(|| anyhow::anyhow!("no such table: {table_name}"))?;

    if let Some(cond) = where_clause {
        let (col_idx, expected) = parse_where_eq(table, cond)?;
        let rows = table
            .rows
            .iter()
            .filter(|row| row.get(col_idx).map(String::as_str) == Some(expected.as_str()))
            .cloned()
            .collect();
        Ok(rows)
    } else {
        Ok(table.rows.clone())
    }
}

fn exec_delete(db: &mut Database, stmt: &str) -> Result<()> {
    let after_kw = stmt["DELETE FROM".len()..].trim();
    let (table_part, where_clause) = split_where(after_kw);
    let table_name = unquote_ident(table_part.trim()).to_ascii_lowercase();
    let table = db
        .tables
        .get_mut(&table_name)
        .ok_or_else(|| anyhow::anyhow!("no such table: {table_name}"))?;

    if let Some(cond) = where_clause {
        let (col_idx, expected) = parse_where_eq(table, cond)?;
        table
            .rows
            .retain(|row| row.get(col_idx).map(String::as_str) != Some(expected.as_str()));
    } else {
        table.rows.clear();
    }
    Ok(())
}

fn split_where(s: &str) -> (&str, Option<&str>) {
    if let Some(idx) = find_kw_outside_quotes(s, "WHERE") {
        (&s[..idx], Some(s[idx + "WHERE".len()..].trim()))
    } else {
        (s, None)
    }
}

fn parse_where_eq(table: &Table, cond: &str) -> Result<(usize, String)> {
    let (col_raw, val_raw) = cond
        .split_once('=')
        .ok_or_else(|| anyhow::anyhow!("unsupported WHERE clause: {cond}"))?;
    let col_name = unquote_ident(col_raw.trim()).to_ascii_lowercase();
    let col_idx = table
        .columns
        .iter()
        .position(|c| c == &col_name)
        .ok_or_else(|| anyhow::anyhow!("no such column: {col_name}"))?;
    let expected = unquote_value(val_raw.trim());
    Ok((col_idx, expected))
}

fn split_statements(sql: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut in_single = false;
    let bytes = sql.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'\'' => {
                if in_single && i + 1 < bytes.len() && bytes[i + 1] == b'\'' {
                    i += 1;
                } else {
                    in_single = !in_single;
                }
            }
            b';' if !in_single => {
                out.push(&sql[start..i]);
                start = i + 1;
            }
            _ => {}
        }
        i += 1;
    }
    if start < sql.len() {
        out.push(&sql[start..]);
    }
    out
}

fn parse_value_list(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut in_single = false;
    let mut chars = s.chars().peekable();
    while let Some(ch) = chars.next() {
        match ch {
            '\'' => {
                if in_single && chars.peek() == Some(&'\'') {
                    chars.next();
                    cur.push('\'');
                } else {
                    in_single = !in_single;
                }
            }
            ',' if !in_single => {
                out.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(ch),
        }
    }
    let last = cur.trim();
    if !last.is_empty() || !out.is_empty() {
        out.push(last.to_string());
    }
    out
}

fn unquote_ident(s: &str) -> &str {
    s.trim_matches(|c| c == '"' || c == '`' || c == '[' || c == ']')
}

fn unquote_value(s: &str) -> String {
    if let Some(inner) = s.strip_prefix('\'').and_then(|v| v.strip_suffix('\'')) {
        inner.replace("''", "'")
    } else {
        s.to_string()
    }
}

fn strip_prefix_ascii_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    if s.len() >= prefix.len() && s[..prefix.len()].eq_ignore_ascii_case(prefix) {
        Some(&s[prefix.len()..])
    } else {
        None
    }
}

fn find_kw_outside_quotes(s: &str, kw: &str) -> Option<usize> {
    let bytes = s.as_bytes();
    let kw_bytes = kw.as_bytes();
    let mut in_single = false;
    let mut i = 0;
    while i + kw_bytes.len() <= bytes.len() {
        if bytes[i] == b'\'' {
            in_single = !in_single;
            i += 1;
            continue;
        }
        if !in_single && s[i..i + kw_bytes.len()].eq_ignore_ascii_case(kw) {
            let before_ok = i == 0 || bytes[i - 1].is_ascii_whitespace();
            let after_idx = i + kw_bytes.len();
            let after_ok = after_idx == bytes.len() || bytes[after_idx].is_ascii_whitespace();
            if before_ok && after_ok {
                return Some(i);
            }
        }
        i += 1;
    }
    None
}

fn escape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            _ => out.push(ch),
        }
    }
    out
}

fn unescape_field(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(ch) = chars.next() {
        if ch == '\\' {
            match chars.next() {
                Some('\\') => out.push('\\'),
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(ch);
        }
    }
    out
}

fn persist_db_file(path: &str, tables: &BTreeMap<String, Table>) -> Result<()> {
    let p = Path::new(path);
    if let Some(parent) = p.parent() {
        if !parent.as_os_str().is_empty() {
            let _ = fs::create_dir_all(parent);
        }
    }
    let mut buf = String::new();
    for (name, table) in tables {
        buf.push_str("TABLE\t");
        buf.push_str(&escape_field(name));
        for col in &table.columns {
            buf.push('\t');
            buf.push_str(&escape_field(col));
        }
        buf.push('\n');
        for row in &table.rows {
            buf.push_str("ROW\t");
            buf.push_str(&escape_field(name));
            for val in row {
                buf.push('\t');
                buf.push_str(&escape_field(val));
            }
            buf.push('\n');
        }
    }
    fs::write(p, buf).with_context(|| format!("failed to persist sqlite db: {path}"))
}

fn load_db_file(path: &str) -> Result<BTreeMap<String, Table>> {
    let text = fs::read_to_string(path).with_context(|| format!("failed to read sqlite db: {path}"))?;
    let mut tables = BTreeMap::new();
    for line in text.lines() {
        let mut parts = line.split('\t');
        match parts.next() {
            Some("TABLE") => {
                if let Some(raw_name) = parts.next() {
                    let name = unescape_field(raw_name);
                    let columns = parts.map(unescape_field).collect();
                    tables.insert(
                        name,
                        Table {
                            columns,
                            rows: Vec::new(),
                        },
                    );
                }
            }
            Some("ROW") => {
                if let Some(raw_name) = parts.next() {
                    let name = unescape_field(raw_name);
                    let row = parts.map(unescape_field).collect();
                    if let Some(table) = tables.get_mut(&name) {
                        table.rows.push(row);
                    }
                }
            }
            _ => {}
        }
    }
    Ok(tables)
}
