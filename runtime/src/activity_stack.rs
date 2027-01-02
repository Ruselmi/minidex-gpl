// SPDX-License-Identifier: GPL-3.0-or-later
//! Host-side model of Android's multi-Activity task stack.
//!
//! The module is a pure data state machine: it owns no VM values and drives no
//! Java code. Instead it records every lifecycle transition an Activity would
//! observe as an ordered [`LifecycleEventRecord`], so a host (such as
//! `AppSession`) can map events onto the stub framework in the right order.
//!
//! Layout:
//! - [`ActivityRecord`]: one Activity instance (task, component, intent,
//!   lifecycle state, saved state and result routing bookkeeping).
//! - [`TaskRecord`]: a back stack of records sharing a task affinity.
//! - [`ActivityStack`]: the full task list (`tasks().last()` is the front
//!   task) plus the transition engine: [`ActivityStack::launch`],
//!   [`ActivityStack::start_activity`],
//!   [`ActivityStack::start_activity_for_result`],
//!   [`ActivityStack::finish_activity`], [`ActivityStack::back`],
//!   [`ActivityStack::recreate`], [`ActivityStack::recreate_all`],
//!   [`ActivityStack::save_instance_state`] and
//!   [`ActivityStack::set_result`].
//!
//! Launch modes follow the Android vocabulary: `standard`, `singleTop`,
//! `singleTask` and `singleInstance`, optionally overridden per intent by
//! `FLAG_ACTIVITY_SINGLE_TOP` / `FLAG_ACTIVITY_CLEAR_TOP` /
//! `FLAG_ACTIVITY_NEW_TASK`. `taskAffinity` defaults to the activity's package
//! name and is only consulted when a new task would be created (`launch`,
//! `FLAG_ACTIVITY_NEW_TASK`, `singleTask`/`singleInstance`).
//!
//! Intent extras are carried as owned [`IntentExtras`] (the same host type
//! used by `AppSession::launch_with_intent`), and saved instance state as
//! owned [`SavedState`] (the same host type used by `AppSession::save_state`),
//! so the two APIs hand off values without VM references.
//!
//! Result routing: [`ActivityStack::start_activity_for_result`] links the new
//! record to its caller by instance id. [`ActivityStack::set_result`] stores
//! the pending result; [`ActivityStack::finish_activity`] (or
//! [`ActivityStack::back`], which always reports `RESULT_CANCELED`) removes
//! the record and queues the result on the caller. The caller receives
//! `OnActivityResult` right before it resumes; if the caller is not currently
//! exposed (something is still on top of it, or its task is in the
//! background) the result waits on the caller until it becomes the front
//! task's top Activity.
//!
//! State snapshots: [`ActivityStack::snapshot`] returns an owned
//! [`StackSnapshot`] (tasks, records, saved states, declarations, id
//! counters) that [`ActivityStack::from_snapshot`] rebuilds into a fresh
//! stack, e.g. after host process death.

use crate::android::LifecycleState;
pub use crate::android::{ExtraValue, IntentExtras, SavedState, SavedValue};
use std::collections::BTreeMap;
use std::fmt;

/// Result code used by Activity results (`Activity.RESULT_OK`).
pub const RESULT_OK: i32 = -1;
/// Result code used when an Activity finishes without `setResult`
/// (`Activity.RESULT_CANCELED`).
pub const RESULT_CANCELED: i32 = 0;
/// First result code available to applications (`Activity.RESULT_FIRST_USER`).
pub const RESULT_FIRST_USER: i32 = 1;

/// `Intent.FLAG_ACTIVITY_NEW_TASK`.
pub const FLAG_ACTIVITY_NEW_TASK: u32 = 0x1000_0000;
/// `Intent.FLAG_ACTIVITY_SINGLE_TOP`.
pub const FLAG_ACTIVITY_SINGLE_TOP: u32 = 0x2000_0000;
/// `Intent.FLAG_ACTIVITY_CLEAR_TOP`.
pub const FLAG_ACTIVITY_CLEAR_TOP: u32 = 0x0400_0000;

/// A fully qualified Android component name (`package/class`).
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ComponentName {
    pub package: String,
    pub class: String,
}

impl ComponentName {
    pub fn new(package: impl Into<String>, class: impl Into<String>) -> Self {
        ComponentName {
            package: package.into(),
            class: class.into(),
        }
    }

    /// `package/class`, the form used by `Intent` component strings.
    pub fn full_name(&self) -> String {
        format!("{}/{}", self.package, self.class)
    }
}

impl fmt::Display for ComponentName {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}/{}", self.package, self.class)
    }
}

/// Android launch mode of an Activity declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum LaunchMode {
    #[default]
    Standard,
    SingleTop,
    SingleTask,
    SingleInstance,
}

impl LaunchMode {
    /// Parse an `android:launchMode` manifest value.
    pub fn from_manifest_name(name: &str) -> Option<Self> {
        match name {
            "standard" => Some(LaunchMode::Standard),
            "singleTop" => Some(LaunchMode::SingleTop),
            "singleTask" => Some(LaunchMode::SingleTask),
            "singleInstance" => Some(LaunchMode::SingleInstance),
            _ => None,
        }
    }

    /// The `android:launchMode` manifest spelling.
    pub fn manifest_name(self) -> &'static str {
        match self {
            LaunchMode::Standard => "standard",
            LaunchMode::SingleTop => "singleTop",
            LaunchMode::SingleTask => "singleTask",
            LaunchMode::SingleInstance => "singleInstance",
        }
    }
}

/// Host representation of an `android.content.Intent`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Intent {
    pub component: Option<ComponentName>,
    pub action: Option<String>,
    pub flags: u32,
    pub extras: IntentExtras,
}

impl Intent {
    pub fn new() -> Self {
        Intent::default()
    }

    /// An Intent addressed directly at a component (what `startActivity`
    /// requires in this host).
    pub fn for_component(component: ComponentName) -> Self {
        Intent {
            component: Some(component),
            ..Intent::default()
        }
    }

    pub fn set_component(mut self, component: ComponentName) -> Self {
        self.component = Some(component);
        self
    }

    pub fn set_action(mut self, action: impl Into<String>) -> Self {
        self.action = Some(action.into());
        self
    }

    pub fn add_flags(mut self, flags: u32) -> Self {
        self.flags |= flags;
        self
    }

    pub fn has_flag(&self, flag: u32) -> bool {
        self.flags & flag != 0
    }

    pub fn put_string(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.extras.put_string(key, value);
        self
    }

    pub fn put_int(mut self, key: impl Into<String>, value: i32) -> Self {
        self.extras.put_int(key, value);
        self
    }

    pub fn put_bool(mut self, key: impl Into<String>, value: bool) -> Self {
        self.extras.put_bool(key, value);
        self
    }

    pub fn put_long(mut self, key: impl Into<String>, value: i64) -> Self {
        self.extras.put_long(key, value);
        self
    }

    pub fn get_extra(&self, key: &str) -> Option<&ExtraValue> {
        self.extras.get(key)
    }

    pub fn component(&self) -> Option<&ComponentName> {
        self.component.as_ref()
    }

    pub fn extras(&self) -> &IntentExtras {
        &self.extras
    }

    pub fn extras_mut(&mut self) -> &mut IntentExtras {
        &mut self.extras
    }
}

/// One recorded Android lifecycle callback delivered to an Activity.
#[derive(Debug, Clone, PartialEq)]
pub enum LifecycleEvent {
    /// `onCreate(Bundle)`: `saved_state` is `Some` when created by a
    /// recreation/restore, `None` for a cold start.
    OnCreate { saved_state: Option<SavedState> },
    OnStart,
    OnResume,
    OnPause,
    OnStop,
    OnDestroy,
    /// `onNewIntent(Intent)`: reused instance (singleTop / singleTask /
    /// singleInstance / CLEAR_TOP).
    OnNewIntent { intent: Intent },
    /// `onSaveInstanceState(Bundle)` with the saved bundle contents.
    OnSaveInstanceState { state: SavedState },
    /// `onRestoreInstanceState(Bundle)` with the restored bundle contents.
    OnRestoreInstanceState { state: SavedState },
    /// `onActivityResult(requestCode, resultCode, data)`.
    OnActivityResult {
        request_code: i32,
        result_code: i32,
        data: Option<Intent>,
    },
}

impl LifecycleEvent {
    /// The Android callback name (`"onCreate"`, `"onResume"`, ...).
    pub fn name(&self) -> &'static str {
        match self {
            LifecycleEvent::OnCreate { .. } => "onCreate",
            LifecycleEvent::OnStart => "onStart",
            LifecycleEvent::OnResume => "onResume",
            LifecycleEvent::OnPause => "onPause",
            LifecycleEvent::OnStop => "onStop",
            LifecycleEvent::OnDestroy => "onDestroy",
            LifecycleEvent::OnNewIntent { .. } => "onNewIntent",
            LifecycleEvent::OnSaveInstanceState { .. } => "onSaveInstanceState",
            LifecycleEvent::OnRestoreInstanceState { .. } => "onRestoreInstanceState",
            LifecycleEvent::OnActivityResult { .. } => "onActivityResult",
        }
    }
}

/// One `(activity, event)` pair in the stack's lifecycle log.
#[derive(Debug, Clone, PartialEq)]
pub struct LifecycleEventRecord {
    pub task_id: u32,
    pub instance_id: u64,
    pub component: ComponentName,
    pub event: LifecycleEvent,
}

impl LifecycleEventRecord {
    pub fn name(&self) -> &'static str {
        self.event.name()
    }
}

/// A result queued on an Activity that is not currently exposed, delivered as
/// `OnActivityResult` the next time that Activity resumes.
#[derive(Debug, Clone, PartialEq)]
pub struct PendingResult {
    pub request_code: i32,
    pub result_code: i32,
    pub data: Option<Intent>,
}

/// One Activity instance in the stack.
#[derive(Debug, Clone, PartialEq)]
pub struct ActivityRecord {
    /// Stable id of this record slot. It survives recreation and relaunch (the
    /// record keeps its position and caller links; `recreations` counts how
    /// many times the Activity object was rebuilt).
    pub instance_id: u64,
    pub task_id: u32,
    pub component: ComponentName,
    /// Current intent (replaced by `onNewIntent` when an instance is reused).
    pub intent: Intent,
    pub launch_mode: LaunchMode,
    pub task_affinity: String,
    pub no_history: bool,
    pub state: LifecycleState,
    /// Last bundle delivered through `onSaveInstanceState`.
    pub saved_state: Option<SavedState>,
    /// Pending result set by `set_result` (delivered when this Activity
    /// finishes, provided it was started for a result).
    pub result_code: Option<i32>,
    pub result_data: Option<Intent>,
    /// Request code this Activity was started with, if any.
    pub request_code: Option<i32>,
    /// Instance id of the Activity that started this one for a result.
    pub caller: Option<u64>,
    /// Results from finished children waiting for this Activity to be exposed.
    pub pending_results: Vec<PendingResult>,
    /// Number of times the Activity object was recreated in this slot.
    pub recreations: u32,
}

impl ActivityRecord {
    pub fn is_resumed(&self) -> bool {
        self.state == LifecycleState::Resumed
    }

    pub fn is_for_result(&self) -> bool {
        self.request_code.is_some()
    }
}

/// A task: an ordered back stack of Activity records sharing an affinity.
#[derive(Debug, Clone, PartialEq)]
pub struct TaskRecord {
    pub task_id: u32,
    pub affinity: String,
    /// True when the task is owned by a `singleInstance` Activity; such a task
    /// never hosts any other Activity.
    pub single_instance: bool,
    /// Bottom-to-top back stack; the last entry is the task's top Activity.
    pub records: Vec<ActivityRecord>,
}

impl TaskRecord {
    pub fn top(&self) -> Option<&ActivityRecord> {
        self.records.last()
    }

    pub fn is_empty(&self) -> bool {
        self.records.is_empty()
    }

    pub fn len(&self) -> usize {
        self.records.len()
    }
}

/// Static declaration of an Activity (the host mirror of `<activity>` in the
/// manifest). Undeclared components behave like `standard` Activities with
/// affinity = package name and `noHistory = false`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ActivityInfo {
    pub component: ComponentName,
    pub launch_mode: LaunchMode,
    pub task_affinity: Option<String>,
    pub no_history: bool,
}

impl ActivityInfo {
    pub fn new(component: ComponentName) -> Self {
        ActivityInfo {
            component,
            launch_mode: LaunchMode::Standard,
            task_affinity: None,
            no_history: false,
        }
    }

    pub fn with_launch_mode(mut self, launch_mode: LaunchMode) -> Self {
        self.launch_mode = launch_mode;
        self
    }

    pub fn with_task_affinity(mut self, affinity: impl Into<String>) -> Self {
        self.task_affinity = Some(affinity.into());
        self
    }

    pub fn with_no_history(mut self, no_history: bool) -> Self {
        self.no_history = no_history;
        self
    }

    /// Effective task affinity (`android:taskAffinity` or the package name).
    pub fn affinity(&self) -> &str {
        match &self.task_affinity {
            Some(a) => a,
            None => &self.component.package,
        }
    }
}

/// Owned snapshot of the whole stack, suitable for saving across a host
/// process restart and rebuilding with [`ActivityStack::from_snapshot`].
#[derive(Debug, Clone, PartialEq)]
pub struct StackSnapshot {
    /// Tasks ordered oldest to front; the last task is the front task.
    pub tasks: Vec<TaskRecord>,
    pub activities: BTreeMap<ComponentName, ActivityInfo>,
    pub next_task_id: u32,
    pub next_instance_id: u64,
}

/// Errors returned by stack operations that reference records or intents.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StackError {
    /// The intent has no component; this host cannot resolve implicit
    /// intents through intent filters.
    MissingComponent,
    /// The referenced instance id does not exist (never created, or finished).
    UnknownActivity(u64),
    /// Request codes passed to `startActivityForResult` must be >= 0.
    InvalidRequestCode(i32),
}

impl fmt::Display for StackError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            StackError::MissingComponent => write!(f, "intent has no component"),
            StackError::UnknownActivity(id) => write!(f, "unknown activity instance {id}"),
            StackError::InvalidRequestCode(code) => {
                write!(f, "invalid request code {code} (must be >= 0)")
            }
        }
    }
}

impl std::error::Error for StackError {}

/// The multi-Activity stack state machine.
#[derive(Debug, Clone)]
pub struct ActivityStack {
    activities: BTreeMap<ComponentName, ActivityInfo>,
    tasks: Vec<TaskRecord>,
    events: Vec<LifecycleEventRecord>,
    next_task_id: u32,
    next_instance_id: u64,
}

impl Default for ActivityStack {
    fn default() -> Self {
        ActivityStack::new()
    }
}

impl ActivityStack {
    pub fn new() -> Self {
        ActivityStack {
            activities: BTreeMap::new(),
            tasks: Vec::new(),
            events: Vec::new(),
            next_task_id: 1,
            next_instance_id: 1,
        }
    }

    // ------------------------------------------------------------------
    // Declarations and accessors
    // ------------------------------------------------------------------

    /// Declare a manifest `<activity>` entry. Redeclaring a component replaces
    /// its earlier declaration.
    pub fn declare(&mut self, info: ActivityInfo) -> &mut Self {
        self.activities.insert(info.component.clone(), info);
        self
    }

    pub fn declared(&self, component: &ComponentName) -> Option<&ActivityInfo> {
        self.activities.get(component)
    }

    /// Tasks ordered oldest to front (`tasks().last()` is the front task).
    pub fn tasks(&self) -> &[TaskRecord] {
        &self.tasks
    }

    pub fn task(&self, task_id: u32) -> Option<&TaskRecord> {
        self.tasks.iter().find(|t| t.task_id == task_id)
    }

    pub fn current_task(&self) -> Option<&TaskRecord> {
        self.tasks.last()
    }

    /// Top Activity of the front task.
    pub fn current_activity(&self) -> Option<&ActivityRecord> {
        self.tasks.last().and_then(|t| t.records.last())
    }

    /// Alias for [`ActivityStack::current_activity`].
    pub fn top(&self) -> Option<&ActivityRecord> {
        self.current_activity()
    }

    /// Look up a live Activity record by instance id.
    pub fn activity(&self, instance_id: u64) -> Option<&ActivityRecord> {
        self.find_instance(instance_id)
            .map(|(ti, ri)| &self.tasks[ti].records[ri])
    }

    pub fn activity_count(&self) -> usize {
        self.tasks.iter().map(|t| t.records.len()).sum()
    }

    pub fn task_count(&self) -> usize {
        self.tasks.len()
    }

    pub fn is_empty(&self) -> bool {
        self.tasks.is_empty()
    }

    /// The lifecycle log accumulated so far, in emission order.
    pub fn events(&self) -> &[LifecycleEventRecord] {
        &self.events
    }

    /// Drain the lifecycle log (useful for per-step assertions).
    pub fn take_events(&mut self) -> Vec<LifecycleEventRecord> {
        std::mem::take(&mut self.events)
    }

    // ------------------------------------------------------------------
    // Snapshots
    // ------------------------------------------------------------------

    /// Take an owned snapshot of the full stack state (no events).
    pub fn snapshot(&self) -> StackSnapshot {
        StackSnapshot {
            tasks: self.tasks.clone(),
            activities: self.activities.clone(),
            next_task_id: self.next_task_id,
            next_instance_id: self.next_instance_id,
        }
    }

    /// Rebuild a stack from a snapshot. Records keep their captured lifecycle
    /// state, task membership, saved state and result links; the event log
    /// starts empty. Call [`ActivityStack::recreate_all`] if the new host
    /// needs to drive activities through a fresh create cycle.
    pub fn from_snapshot(snapshot: StackSnapshot) -> Self {
        ActivityStack {
            activities: snapshot.activities,
            tasks: snapshot.tasks,
            events: Vec::new(),
            next_task_id: snapshot.next_task_id,
            next_instance_id: snapshot.next_instance_id,
        }
    }

    /// Replace this stack's state (tasks, declarations, id counters) with a
    /// snapshot; the event log is cleared.
    pub fn restore_snapshot(&mut self, snapshot: StackSnapshot) {
        self.activities = snapshot.activities;
        self.tasks = snapshot.tasks;
        self.next_task_id = snapshot.next_task_id;
        self.next_instance_id = snapshot.next_instance_id;
        self.events.clear();
    }

    // ------------------------------------------------------------------
    // Public launch operations
    // ------------------------------------------------------------------

    /// Launch an Activity from outside any Activity (launcher / home screen).
    /// Behaves as if `FLAG_ACTIVITY_NEW_TASK` were set: an existing task with
    /// a matching affinity is reused, otherwise a new task is created.
    pub fn launch(&mut self, intent: Intent) -> Result<u64, StackError> {
        self.start_inner(None, intent, None, true)
    }

    /// Start an Activity from an existing Activity.
    pub fn start_activity(&mut self, caller: u64, intent: Intent) -> Result<u64, StackError> {
        self.start_inner(Some(caller), intent, None, false)
    }

    /// Start an Activity for a result. When the started Activity finishes it
    /// delivers `OnActivityResult(request_code, result_code, data)` to the
    /// caller right before the caller resumes.
    pub fn start_activity_for_result(
        &mut self,
        caller: u64,
        intent: Intent,
        request_code: i32,
    ) -> Result<u64, StackError> {
        self.start_inner(Some(caller), intent, Some(request_code), false)
    }

    /// Store the pending result an Activity will report when it finishes.
    pub fn set_result(
        &mut self,
        instance_id: u64,
        result_code: i32,
        data: Option<Intent>,
    ) -> Result<(), StackError> {
        let (ti, ri) = self
            .find_instance(instance_id)
            .ok_or(StackError::UnknownActivity(instance_id))?;
        self.tasks[ti].records[ri].result_code = Some(result_code);
        self.tasks[ti].records[ri].result_data = data;
        Ok(())
    }

    /// Finish a specific Activity. If it was started for a result, its stored
    /// result (or `RESULT_CANCELED` when none was set) is routed to the
    /// caller when the caller is exposed.
    pub fn finish_activity(&mut self, instance_id: u64) -> Result<(), StackError> {
        self.finish_instance(instance_id, false)
    }

    /// The system back button: finish the top Activity of the front task with
    /// `RESULT_CANCELED`, exposing the next Activity (or the previous task's
    /// top, or nothing when the stack is empty). Returns the finished
    /// instance id.
    pub fn back(&mut self) -> Result<Option<u64>, StackError> {
        let Some(top) = self.tasks.last().and_then(|t| t.records.last()) else {
            return Ok(None);
        };
        let id = top.instance_id;
        self.finish_instance(id, true)?;
        Ok(Some(id))
    }

    /// Save instance state produced by the Activity's `onSaveInstanceState`.
    /// Stored on the record and passed to `OnCreate` / `OnRestoreInstanceState`
    /// on recreation.
    pub fn save_instance_state(
        &mut self,
        instance_id: u64,
        state: SavedState,
    ) -> Result<(), StackError> {
        let (ti, ri) = self
            .find_instance(instance_id)
            .ok_or(StackError::UnknownActivity(instance_id))?;
        self.tasks[ti].records[ri].saved_state = Some(state.clone());
        self.emit(instance_id, LifecycleEvent::OnSaveInstanceState { state });
        Ok(())
    }

    /// Recreate one Activity in place (configuration change / `recreate()`):
    /// `onPause` (if resumed), `onSaveInstanceState` (reusing a state already
    /// delivered through [`ActivityStack::save_instance_state`], or an empty
    /// bundle), `onStop`, `onDestroy`, then `onCreate(saved)`, `onStart`,
    /// `onRestoreInstanceState(saved)` and `onResume` when the Activity was
    /// resumed. The record keeps its instance id, task slot, caller link and
    /// result code; `recreations` is incremented.
    pub fn recreate(&mut self, instance_id: u64) -> Result<(), StackError> {
        let (ti, ri) = self
            .find_instance(instance_id)
            .ok_or(StackError::UnknownActivity(instance_id))?;
        self.recreate_record(ti, ri);
        Ok(())
    }

    /// Apply a configuration change to every Activity in every task. Each
    /// Activity goes through the same save/destroy/create/restore sequence as
    /// [`ActivityStack::recreate`], preserving task membership and order; the
    /// front task's top ends resumed.
    pub fn recreate_all(&mut self) {
        for ti in 0..self.tasks.len() {
            for ri in 0..self.tasks[ti].records.len() {
                self.recreate_record(ti, ri);
            }
        }
    }

    // ------------------------------------------------------------------
    // Internal helpers: lookup, events, states
    // ------------------------------------------------------------------

    fn info_for(&self, component: &ComponentName) -> ActivityInfo {
        match self.activities.get(component) {
            Some(info) => info.clone(),
            None => ActivityInfo::new(component.clone()),
        }
    }

    fn find_instance(&self, instance_id: u64) -> Option<(usize, usize)> {
        for (ti, task) in self.tasks.iter().enumerate() {
            if let Some(ri) = task.records.iter().position(|r| r.instance_id == instance_id) {
                return Some((ti, ri));
            }
        }
        None
    }

    fn resumed_location(&self) -> Option<(usize, usize)> {
        for (ti, task) in self.tasks.iter().enumerate() {
            for (ri, rec) in task.records.iter().enumerate() {
                if rec.state == LifecycleState::Resumed {
                    return Some((ti, ri));
                }
            }
        }
        None
    }

    fn find_component(&self, component: &ComponentName) -> Option<u64> {
        for task in self.tasks.iter().rev() {
            for rec in task.records.iter().rev() {
                if &rec.component == component {
                    return Some(rec.instance_id);
                }
            }
        }
        None
    }

    /// Most recent task whose affinity matches, skipping single-instance
    /// tasks (they never host other Activities).
    fn find_task_for_affinity(&self, affinity: &str) -> Option<usize> {
        for ti in (0..self.tasks.len()).rev() {
            let task = &self.tasks[ti];
            if !task.single_instance && task.affinity == affinity {
                return Some(ti);
            }
        }
        None
    }

    fn emit(&mut self, instance_id: u64, event: LifecycleEvent) {
        if let Some((ti, ri)) = self.find_instance(instance_id) {
            let rec = &self.tasks[ti].records[ri];
            self.events.push(LifecycleEventRecord {
                task_id: rec.task_id,
                instance_id,
                component: rec.component.clone(),
                event,
            });
        }
    }

    fn set_state(&mut self, instance_id: u64, state: LifecycleState) {
        if let Some((ti, ri)) = self.find_instance(instance_id) {
            self.tasks[ti].records[ri].state = state;
        }
    }

    // ------------------------------------------------------------------
    // Internal helpers: lifecycle transitions
    // ------------------------------------------------------------------

    /// Pause whichever Activity is currently resumed; returns its id.
    fn pause_resumed(&mut self) -> Option<u64> {
        let (ti, ri) = self.resumed_location()?;
        let id = self.tasks[ti].records[ri].instance_id;
        self.emit(id, LifecycleEvent::OnPause);
        self.set_state(id, LifecycleState::Paused);
        Some(id)
    }

    /// Stop a record (pausing it first if it is still resumed) and finish it
    /// if it is declared `noHistory`.
    fn stop_record(&mut self, id: u64) {
        let Some((ti, ri)) = self.find_instance(id) else {
            return;
        };
        let stopped = match self.tasks[ti].records[ri].state {
            LifecycleState::Resumed => {
                self.emit(id, LifecycleEvent::OnPause);
                self.set_state(id, LifecycleState::Paused);
                self.emit(id, LifecycleEvent::OnStop);
                self.set_state(id, LifecycleState::Stopped);
                true
            }
            LifecycleState::Paused | LifecycleState::Started => {
                self.emit(id, LifecycleEvent::OnStop);
                self.set_state(id, LifecycleState::Stopped);
                true
            }
            _ => false,
        };
        if stopped && self.tasks[ti].records[ri].no_history {
            let _ = self.finish_instance(id, false);
        }
    }

    /// Drive a non-exposed record toward Resumed: deliver a pending
    /// `OnNewIntent` first, then `onStart` if stopped, queued results, and
    /// `onResume`.
    fn activate_record(&mut self, id: u64, new_intent: Option<Intent>) {
        let Some((ti, ri)) = self.find_instance(id) else {
            return;
        };
        let state = self.tasks[ti].records[ri].state;
        if state == LifecycleState::Destroyed {
            return;
        }
        if let Some(intent) = new_intent {
            self.tasks[ti].records[ri].intent = intent.clone();
            self.emit(id, LifecycleEvent::OnNewIntent { intent });
        }
        if state == LifecycleState::Stopped || state == LifecycleState::Created {
            self.emit(id, LifecycleEvent::OnStart);
            self.set_state(id, LifecycleState::Started);
        }
        let pending = std::mem::take(&mut self.tasks[ti].records[ri].pending_results);
        for p in pending {
            self.emit(
                id,
                LifecycleEvent::OnActivityResult {
                    request_code: p.request_code,
                    result_code: p.result_code,
                    data: p.data,
                },
            );
        }
        if self.tasks[ti].records[ri].state != LifecycleState::Resumed {
            self.emit(id, LifecycleEvent::OnResume);
            self.set_state(id, LifecycleState::Resumed);
        }
    }

    /// Bring an existing record (or its task) to the front, pausing the
    /// previously resumed Activity and stopping it afterwards. Optionally
    /// delivers a new intent via `onNewIntent`.
    fn bring_to_front(&mut self, id: u64, new_intent: Option<Intent>) -> Result<(), StackError> {
        let (ti, ri) = self
            .find_instance(id)
            .ok_or(StackError::UnknownActivity(id))?;
        let front_top =
            ti == self.tasks.len() - 1 && ri == self.tasks[ti].records.len() - 1;
        if front_top && self.tasks[ti].records[ri].state == LifecycleState::Resumed {
            if let Some(intent) = new_intent {
                self.tasks[ti].records[ri].intent = intent.clone();
                self.emit(id, LifecycleEvent::OnNewIntent { intent });
            }
            return Ok(());
        }
        let prev = self.pause_resumed();
        self.activate_record(id, new_intent);
        if let Some((ti2, _)) = self.find_instance(id) {
            if ti2 != self.tasks.len() - 1 {
                let task = self.tasks.remove(ti2);
                self.tasks.push(task);
            }
        }
        if let Some(pid) = prev {
            if pid != id {
                self.stop_record(pid);
            }
        }
        Ok(())
    }

    /// Emit the teardown sequence for a record: pause if resumed, stop if
    /// visible, then destroy. Does not change the task structure.
    fn destruction_events(&mut self, id: u64) {
        let Some((ti, ri)) = self.find_instance(id) else {
            return;
        };
        match self.tasks[ti].records[ri].state {
            LifecycleState::Resumed => {
                self.emit(id, LifecycleEvent::OnPause);
                self.set_state(id, LifecycleState::Paused);
                self.emit(id, LifecycleEvent::OnStop);
                self.set_state(id, LifecycleState::Stopped);
            }
            LifecycleState::Paused | LifecycleState::Started => {
                self.emit(id, LifecycleEvent::OnStop);
                self.set_state(id, LifecycleState::Stopped);
            }
            _ => {}
        }
        self.emit(id, LifecycleEvent::OnDestroy);
        self.set_state(id, LifecycleState::Destroyed);
    }

    /// Destroy and remove every record above `keep_idx` (result delivery is
    /// dropped, since the whole chain above is going away).
    fn clear_above(&mut self, task_idx: usize, keep_idx: usize) {
        while self.tasks[task_idx].records.len() > keep_idx + 1 {
            let id = self.tasks[task_idx]
                .records
                .last()
                .map(|r| r.instance_id)
                .unwrap();
            self.destruction_events(id);
            self.tasks[task_idx].records.pop();
        }
    }

    /// Destroy and remove every record in a task (the task itself stays).
    fn clear_all_records(&mut self, task_idx: usize) {
        while let Some(id) = self.tasks[task_idx].records.last().map(|r| r.instance_id) {
            self.destruction_events(id);
            self.tasks[task_idx].records.pop();
        }
    }

    /// Resume the front task's top Activity after a finish exposed it, or the
    /// new front task when the previous task emptied.
    fn resume_exposed_top(&mut self) {
        let Some(top) = self.tasks.last().and_then(|t| t.records.last()) else {
            return;
        };
        if top.state == LifecycleState::Resumed {
            return;
        }
        let id = top.instance_id;
        self.activate_record(id, None);
    }

    fn create_task(&mut self, affinity: &str, single_instance: bool) -> usize {
        let task_id = self.next_task_id;
        self.next_task_id += 1;
        self.tasks.push(TaskRecord {
            task_id,
            affinity: affinity.to_string(),
            single_instance,
            records: Vec::new(),
        });
        self.tasks.len() - 1
    }

    /// Append a brand new Activity to a task, run create/start/resume, bring
    /// the task to the front and stop the previously resumed Activity.
    fn create_and_start(
        &mut self,
        task_idx: usize,
        intent: Intent,
        info: &ActivityInfo,
        request_code: Option<i32>,
        caller: Option<u64>,
    ) -> u64 {
        let prev = self.pause_resumed();
        let id = self.next_instance_id;
        self.next_instance_id += 1;
        let task_id = self.tasks[task_idx].task_id;
        let record = ActivityRecord {
            instance_id: id,
            task_id,
            component: info.component.clone(),
            intent,
            launch_mode: info.launch_mode,
            task_affinity: info.affinity().to_string(),
            no_history: info.no_history,
            state: LifecycleState::Created,
            saved_state: None,
            result_code: None,
            result_data: None,
            request_code,
            caller,
            pending_results: Vec::new(),
            recreations: 0,
        };
        self.tasks[task_idx].records.push(record);
        self.emit(id, LifecycleEvent::OnCreate { saved_state: None });
        self.emit(id, LifecycleEvent::OnStart);
        self.set_state(id, LifecycleState::Started);
        self.emit(id, LifecycleEvent::OnResume);
        self.set_state(id, LifecycleState::Resumed);
        if task_idx != self.tasks.len() - 1 {
            let task = self.tasks.remove(task_idx);
            self.tasks.push(task);
        }
        if let Some(pid) = prev {
            if pid != id {
                self.stop_record(pid);
            }
        }
        id
    }

    fn finish_instance(&mut self, id: u64, force_cancel: bool) -> Result<(), StackError> {
        let (ti, ri) = self
            .find_instance(id)
            .ok_or(StackError::UnknownActivity(id))?;
        let was_front = ti == self.tasks.len() - 1;
        let was_top = ri == self.tasks[ti].records.len() - 1;
        let rec = &self.tasks[ti].records[ri];
        let request_code = rec.request_code;
        let caller = rec.caller;
        let result = if request_code.is_some() {
            if force_cancel {
                Some((RESULT_CANCELED, None))
            } else {
                Some((
                    rec.result_code.unwrap_or(RESULT_CANCELED),
                    rec.result_data.clone(),
                ))
            }
        } else {
            None
        };

        self.destruction_events(id);
        self.tasks[ti].records.remove(ri);
        if self.tasks[ti].records.is_empty() {
            self.tasks.remove(ti);
        }

        if let (Some(request_code), Some(caller_id), Some((result_code, data))) =
            (request_code, caller, result)
        {
            if let Some((cti, cri)) = self.find_instance(caller_id) {
                self.tasks[cti].records[cri].pending_results.push(PendingResult {
                    request_code,
                    result_code,
                    data,
                });
            }
        }

        if was_front && was_top {
            self.resume_exposed_top();
        }
        Ok(())
    }

    /// Recreate the record at `(ti, ri)` in place. Structure (tasks, records,
    /// ids, caller links) is untouched.
    fn recreate_record(&mut self, ti: usize, ri: usize) {
        let id = self.tasks[ti].records[ri].instance_id;
        let old_state = self.tasks[ti].records[ri].state;

        if old_state == LifecycleState::Resumed {
            self.emit(id, LifecycleEvent::OnPause);
            self.set_state(id, LifecycleState::Paused);
        }
        let saved = match self.tasks[ti].records[ri].saved_state.clone() {
            Some(state) => state,
            None => {
                let state = SavedState::new();
                self.tasks[ti].records[ri].saved_state = Some(state.clone());
                self.emit(id, LifecycleEvent::OnSaveInstanceState { state: state.clone() });
                state
            }
        };
        if matches!(
            old_state,
            LifecycleState::Resumed | LifecycleState::Paused | LifecycleState::Started
        ) {
            self.emit(id, LifecycleEvent::OnStop);
            self.set_state(id, LifecycleState::Stopped);
        }
        self.emit(id, LifecycleEvent::OnDestroy);
        self.set_state(id, LifecycleState::Destroyed);

        self.tasks[ti].records[ri].recreations += 1;
        self.tasks[ti].records[ri].result_code = None;
        self.tasks[ti].records[ri].result_data = None;

        self.emit(
            id,
            LifecycleEvent::OnCreate {
                saved_state: Some(saved.clone()),
            },
        );
        self.set_state(id, LifecycleState::Created);
        if old_state == LifecycleState::Created {
            return;
        }
        self.emit(id, LifecycleEvent::OnStart);
        self.set_state(id, LifecycleState::Started);
        self.emit(id, LifecycleEvent::OnRestoreInstanceState { state: saved });
        match old_state {
            LifecycleState::Resumed => {
                self.emit(id, LifecycleEvent::OnResume);
                self.set_state(id, LifecycleState::Resumed);
            }
            _ => {
                self.emit(id, LifecycleEvent::OnStop);
                self.set_state(id, LifecycleState::Stopped);
            }
        }
    }

    /// CLEAR_TOP handling inside `task_idx`: if the target component exists in
    /// the task, everything above it is destroyed and the target is either
    /// reused (`single_top`) or relaunched in place. Returns the resulting
    /// instance id, or `None` when the target is not in the task.
    fn clear_top_in_task(
        &mut self,
        task_idx: usize,
        component: &ComponentName,
        intent: &Intent,
        single_top: bool,
        info: &ActivityInfo,
    ) -> Option<u64> {
        let target_idx = self.tasks[task_idx]
            .records
            .iter()
            .rposition(|r| &r.component == component)?;
        self.clear_above(task_idx, target_idx);
        let target_id = self.tasks[task_idx].records[target_idx].instance_id;

        if single_top || info.launch_mode == LaunchMode::SingleTop {
            let _ = self.bring_to_front(target_id, Some(intent.clone()));
            return Some(target_id);
        }

        let was_resumed = self.tasks[task_idx].records[target_idx].state
            == LifecycleState::Resumed;
        let prev = if was_resumed {
            None
        } else {
            self.pause_resumed()
        };
        self.destruction_events(target_id);
        {
            let rec = &mut self.tasks[task_idx].records[target_idx];
            rec.state = LifecycleState::Created;
            rec.intent = intent.clone();
            rec.saved_state = None;
            rec.result_code = None;
            rec.result_data = None;
            rec.pending_results.clear();
            rec.recreations += 1;
        }
        self.emit(target_id, LifecycleEvent::OnCreate { saved_state: None });
        self.emit(target_id, LifecycleEvent::OnStart);
        self.set_state(target_id, LifecycleState::Started);
        self.emit(target_id, LifecycleEvent::OnResume);
        self.set_state(target_id, LifecycleState::Resumed);
        if task_idx != self.tasks.len() - 1 {
            let task = self.tasks.remove(task_idx);
            self.tasks.push(task);
        }
        if let Some(pid) = prev {
            if pid != target_id {
                self.stop_record(pid);
            }
        }
        Some(target_id)
    }

    /// Shared implementation of `launch` / `start_activity` /
    /// `start_activity_for_result`.
    fn start_inner(
        &mut self,
        caller: Option<u64>,
        intent: Intent,
        request_code: Option<i32>,
        external: bool,
    ) -> Result<u64, StackError> {
        if let Some(code) = request_code {
            if code < 0 {
                return Err(StackError::InvalidRequestCode(code));
            }
        }
        let component = match intent.component.clone() {
            Some(c) => c,
            None => return Err(StackError::MissingComponent),
        };
        let info = self.info_for(&component);
        let caller_loc = match caller {
            Some(id) => Some(
                self.find_instance(id)
                    .ok_or(StackError::UnknownActivity(id))?,
            ),
            None => None,
        };
        let caller_link = if request_code.is_some() { caller } else { None };

        let new_task_flag = intent.has_flag(FLAG_ACTIVITY_NEW_TASK);
        let single_top_flag = intent.has_flag(FLAG_ACTIVITY_SINGLE_TOP);
        let clear_top_flag = intent.has_flag(FLAG_ACTIVITY_CLEAR_TOP);
        let single_top = single_top_flag || info.launch_mode == LaunchMode::SingleTop;
        let caller_task_single_instance = match caller_loc {
            Some((ti, _)) => self.tasks[ti].single_instance,
            None => false,
        };
        let task_mode = external
            || new_task_flag
            || matches!(
                info.launch_mode,
                LaunchMode::SingleTask | LaunchMode::SingleInstance
            )
            || caller_task_single_instance;

        if task_mode {
            match info.launch_mode {
                LaunchMode::SingleInstance => {
                    if let Some(existing) = self.find_component(&component) {
                        self.bring_to_front(existing, Some(intent))?;
                        return Ok(existing);
                    }
                    let ti = self.create_task(info.affinity(), true);
                    return Ok(self.create_and_start(ti, intent, &info, request_code, caller_link));
                }
                LaunchMode::SingleTask => {
                    if let Some(existing) = self.find_component(&component) {
                        let (ti, ri) = self.find_instance(existing).unwrap();
                        self.clear_above(ti, ri);
                        self.bring_to_front(existing, Some(intent))?;
                        return Ok(existing);
                    }
                    if let Some(ti) = self.find_task_for_affinity(info.affinity()) {
                        self.clear_all_records(ti);
                        return Ok(
                            self.create_and_start(ti, intent, &info, request_code, caller_link)
                        );
                    }
                    let ti = self.create_task(info.affinity(), false);
                    return Ok(self.create_and_start(ti, intent, &info, request_code, caller_link));
                }
                LaunchMode::Standard | LaunchMode::SingleTop => {
                    if let Some(ti) = self.find_task_for_affinity(info.affinity()) {
                        if clear_top_flag {
                            if let Some(id) = self.clear_top_in_task(
                                ti,
                                &component,
                                &intent,
                                single_top,
                                &info,
                            ) {
                                return Ok(id);
                            }
                        }
                        let top_matches = self.tasks[ti]
                            .records
                            .last()
                            .map(|r| r.component == component)
                            .unwrap_or(false);
                        if top_matches && single_top {
                            let id = self.tasks[ti].records.last().unwrap().instance_id;
                            self.bring_to_front(id, Some(intent))?;
                            return Ok(id);
                        }
                        return Ok(
                            self.create_and_start(ti, intent, &info, request_code, caller_link)
                        );
                    }
                    let ti = self.create_task(info.affinity(), false);
                    return Ok(self.create_and_start(ti, intent, &info, request_code, caller_link));
                }
            }
        }

        // Launch into the caller's task.
        let (cti, _) = caller_loc.expect("non task-mode launches have a caller");
        if clear_top_flag {
            if let Some(id) =
                self.clear_top_in_task(cti, &component, &intent, single_top, &info)
            {
                return Ok(id);
            }
        }
        let top_matches = self.tasks[cti]
            .records
            .last()
            .map(|r| r.component == component)
            .unwrap_or(false);
        if top_matches && single_top {
            let id = self.tasks[cti].records.last().unwrap().instance_id;
            self.bring_to_front(id, Some(intent))?;
            return Ok(id);
        }
        Ok(self.create_and_start(cti, intent, &info, request_code, caller_link))
    }
}
