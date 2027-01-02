// SPDX-License-Identifier: GPL-3.0-or-later
//! Minimal Android app services state for M8 HLE:
//! - `ContentProviderRegistry` (in-memory URI tables + cursors)
//! - `WorkManagerState` (FIFO background job queue)
//! - `NotificationCenter` (channels + active notifications)

use std::collections::{BTreeMap, HashMap};

#[derive(Debug)]
struct Cursor {
    rows: Vec<BTreeMap<String, String>>,
    index: Option<usize>,
    started: bool,
}

#[derive(Debug, Default)]
pub struct ContentProviderRegistry {
    tables: HashMap<String, Vec<(u64, BTreeMap<String, String>)>>,
    cursors: HashMap<u64, Cursor>,
    next_row_id: u64,
    next_cursor_id: u64,
}

impl ContentProviderRegistry {
    pub fn new() -> Self {
        Self {
            tables: HashMap::new(),
            cursors: HashMap::new(),
            next_row_id: 1,
            next_cursor_id: 1,
        }
    }

    pub fn insert(&mut self, uri: &str, row: BTreeMap<String, String>) -> u64 {
        let id = self.next_row_id;
        self.next_row_id += 1;
        self.tables.entry(uri.to_string()).or_default().push((id, row));
        id
    }

    pub fn query(
        &mut self,
        uri: &str,
        filter_col: Option<&str>,
        filter_val: Option<&str>,
    ) -> u64 {
        let rows = self
            .tables
            .get(uri)
            .map(|table| {
                table
                    .iter()
                    .filter(|(_, row)| match (filter_col, filter_val) {
                        (Some(col), Some(val)) => row.get(col).map(String::as_str) == Some(val),
                        _ => true,
                    })
                    .map(|(_, row)| row.clone())
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();

        let cursor_id = self.next_cursor_id;
        self.next_cursor_id += 1;
        self.cursors.insert(
            cursor_id,
            Cursor {
                rows,
                index: None,
                started: false,
            },
        );
        cursor_id
    }

    pub fn cursor_next(&mut self, cursor_id: u64) -> bool {
        let Some(cursor) = self.cursors.get_mut(&cursor_id) else {
            return false;
        };
        if cursor.rows.is_empty() {
            cursor.started = true;
            cursor.index = None;
            return false;
        }
        if !cursor.started {
            cursor.started = true;
            cursor.index = Some(0);
            return true;
        }
        match cursor.index {
            Some(i) if i + 1 < cursor.rows.len() => {
                cursor.index = Some(i + 1);
                true
            }
            _ => {
                cursor.index = None;
                false
            }
        }
    }

    pub fn cursor_get(&self, cursor_id: u64, col: &str) -> Option<&str> {
        let cursor = self.cursors.get(&cursor_id)?;
        let idx = cursor.index?;
        cursor.rows.get(idx)?.get(col).map(String::as_str)
    }

    pub fn cursor_close(&mut self, cursor_id: u64) {
        self.cursors.remove(&cursor_id);
    }

    pub fn update(&mut self, uri: &str, key: &str, val: &str) -> usize {
        let Some(table) = self.tables.get_mut(uri) else {
            return 0;
        };
        let mut updated = 0usize;
        for (_, row) in table.iter_mut() {
            row.insert(key.to_string(), val.to_string());
            updated += 1;
        }
        updated
    }

    pub fn delete(&mut self, uri: &str, key: &str, val: &str) -> usize {
        let Some(table) = self.tables.get_mut(uri) else {
            return 0;
        };
        let before = table.len();
        table.retain(|(_, row)| row.get(key).map(String::as_str) != Some(val));
        before - table.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WorkState {
    Enqueued,
    Running,
    Succeeded,
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct WorkRequest {
    pub id: u64,
    pub tag: String,
    pub worker_class: String,
    pub state: WorkState,
}

#[derive(Debug, Default)]
pub struct WorkManagerState {
    jobs: HashMap<u64, WorkRequest>,
    order: Vec<u64>,
    next_id: u64,
}

impl WorkManagerState {
    pub fn new() -> Self {
        Self {
            jobs: HashMap::new(),
            order: Vec::new(),
            next_id: 1,
        }
    }

    pub fn enqueue(&mut self, tag: &str, worker_class: &str) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        self.jobs.insert(
            id,
            WorkRequest {
                id,
                tag: tag.to_string(),
                worker_class: worker_class.to_string(),
                state: WorkState::Enqueued,
            },
        );
        self.order.push(id);
        id
    }

    pub fn run_pending(&mut self) -> usize {
        let mut ran = 0usize;
        for &id in &self.order {
            if let Some(job) = self.jobs.get_mut(&id) {
                if job.state == WorkState::Enqueued {
                    job.state = WorkState::Running;
                    job.state = WorkState::Succeeded;
                    ran += 1;
                }
            }
        }
        ran
    }

    pub fn get_state(&self, id: u64) -> Option<WorkState> {
        self.jobs.get(&id).map(|j| j.state)
    }

    pub fn cancel(&mut self, id: u64) -> bool {
        let Some(job) = self.jobs.get_mut(&id) else {
            return false;
        };
        match job.state {
            WorkState::Enqueued | WorkState::Running => {
                job.state = WorkState::Cancelled;
                true
            }
            WorkState::Succeeded | WorkState::Cancelled => false,
        }
    }
}

#[derive(Debug, Clone)]
pub struct NotificationEntry {
    pub id: u32,
    pub channel: String,
    pub title: String,
    pub body: String,
}

#[derive(Debug, Default)]
pub struct NotificationCenter {
    channels: HashMap<String, String>,
    active: HashMap<u32, NotificationEntry>,
}

impl NotificationCenter {
    pub fn new() -> Self {
        Self {
            channels: HashMap::new(),
            active: HashMap::new(),
        }
    }

    pub fn create_channel(&mut self, id: &str, name: &str) {
        self.channels.insert(id.to_string(), name.to_string());
    }

    pub fn notify(&mut self, id: u32, channel: &str, title: &str, body: &str) {
        self.active.insert(
            id,
            NotificationEntry {
                id,
                channel: channel.to_string(),
                title: title.to_string(),
                body: body.to_string(),
            },
        );
    }

    pub fn cancel(&mut self, id: u32) {
        self.active.remove(&id);
    }

    pub fn active_count(&self) -> usize {
        self.active.len()
    }
}
