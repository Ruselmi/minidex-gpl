// SPDX-License-Identifier: GPL-3.0-or-later
//! M2 app host: loads an APK's DEX files alongside the bundled Android stub
//! framework, instantiates the launcher Activity, drives its lifecycle, and
//! exposes basic view interaction.
//!
//! Saved instance state:
//! - [`AppSession::launch`] creates a fresh, empty `android.os.Bundle` and
//!   passes it to `onCreate` (the historical host behaviour).
//! - [`AppSession::launch_with_state`] passes Java `null` for
//!   `savedInstanceState` when given `None` (a true cold start), or restores an
//!   [`SavedState`] previously returned by [`AppSession::save_state`].
//! - [`SavedState`] is an owned, VM-independent snapshot of a Bundle produced
//!   by driving `Activity.onSaveInstanceState(Bundle)` and reading the
//!   resulting Bundle back through its public Java API. Because it contains no
//!   [`Value`] references it can be stored between two separate [`Vm`]
//!   instances (or serialized by the host) and rebuilt into a new Bundle when
//!   the activity is recreated.
//!
//! Launch intents:
//! - [`AppSession::launch_with_intent`] creates an `android.content.Intent`,
//!   populates it with an [`IntentExtras`] map (string/int/bool/long values),
//!   and installs it on the Activity via `setIntent` before `onCreate`, so
//!   `getIntent()` returns it from the first lifecycle callback.
//!
//! Host-backed services:
//! - The launch also attaches a clone of the APK manifest to the VM
//!   (`Vm::attach_manifest`), so `PackageManager`, `ActivityManager` and
//!   `WindowManager`/`Display` calls are answered from real package metadata
//!   instead of the bundled Java stubs (see `notes/m4-services.md`).

use crate::apk::{Apk, Manifest};
use crate::dex::Dex;
use crate::vm::{Fault, Value, Vm};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::Path;
use std::rc::Rc;

pub const STUB_DEX: &[u8] = include_bytes!("../framework/android_stubs.dex");

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LifecycleState {
    Created,
    Started,
    Resumed,
    Paused,
    Stopped,
    Destroyed,
}

/// One value stored in a saved `android.os.Bundle`, converted to plain host
/// data so it survives independently of the VM that produced it.
#[derive(Debug, Clone, PartialEq)]
pub enum SavedValue {
    Bool(bool),
    Int(i32),
    Long(i64),
    Float(f32),
    Double(f64),
    String(String),
    Bundle(SavedState),
}

impl SavedValue {
    pub fn as_bool(&self) -> Option<bool> {
        match self {
            SavedValue::Bool(b) => Some(*b),
            _ => None,
        }
    }

    pub fn as_int(&self) -> Option<i32> {
        match self {
            SavedValue::Int(i) => Some(*i),
            _ => None,
        }
    }

    pub fn as_long(&self) -> Option<i64> {
        match self {
            SavedValue::Long(l) => Some(*l),
            _ => None,
        }
    }

    pub fn as_float(&self) -> Option<f32> {
        match self {
            SavedValue::Float(f) => Some(*f),
            _ => None,
        }
    }

    pub fn as_double(&self) -> Option<f64> {
        match self {
            SavedValue::Double(d) => Some(*d),
            _ => None,
        }
    }

    pub fn as_str(&self) -> Option<&str> {
        match self {
            SavedValue::String(s) => Some(s),
            _ => None,
        }
    }

    pub fn as_bundle(&self) -> Option<&SavedState> {
        match self {
            SavedValue::Bundle(b) => Some(b),
            _ => None,
        }
    }
}

/// An owned snapshot of an `android.os.Bundle` written by an Activity's
/// `onSaveInstanceState`. Values are keyed in a `BTreeMap` so ordering and
/// equality are deterministic, and no VM references are retained.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct SavedState {
    entries: BTreeMap<String, SavedValue>,
}

impl SavedState {
    pub fn new() -> Self {
        SavedState::default()
    }

    pub fn get(&self, key: &str) -> Option<&SavedValue> {
        self.entries.get(key)
    }

    pub fn insert(&mut self, key: impl Into<String>, value: SavedValue) {
        self.entries.insert(key.into(), value);
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &SavedValue)> {
        self.entries.iter()
    }
}

/// One extra value passed to an Activity through an `Intent`. Limited to the
/// value kinds the bundled Intent/Bundle stubs can store.
#[derive(Debug, Clone, PartialEq)]
pub enum ExtraValue {
    String(String),
    Int(i32),
    Bool(bool),
    Long(i64),
}

/// Owned, VM-independent set of Intent extras keyed by name.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct IntentExtras {
    entries: BTreeMap<String, ExtraValue>,
}

impl IntentExtras {
    pub fn new() -> Self {
        IntentExtras::default()
    }

    pub fn insert(&mut self, key: impl Into<String>, value: ExtraValue) -> &mut Self {
        self.entries.insert(key.into(), value);
        self
    }

    pub fn put_string(&mut self, key: impl Into<String>, value: impl Into<String>) -> &mut Self {
        self.insert(key, ExtraValue::String(value.into()))
    }

    pub fn put_int(&mut self, key: impl Into<String>, value: i32) -> &mut Self {
        self.insert(key, ExtraValue::Int(value))
    }

    pub fn put_bool(&mut self, key: impl Into<String>, value: bool) -> &mut Self {
        self.insert(key, ExtraValue::Bool(value))
    }

    pub fn put_long(&mut self, key: impl Into<String>, value: i64) -> &mut Self {
        self.insert(key, ExtraValue::Long(value))
    }

    pub fn get(&self, key: &str) -> Option<&ExtraValue> {
        self.entries.get(key)
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn iter(&self) -> impl Iterator<Item = (&String, &ExtraValue)> {
        self.entries.iter()
    }
}

pub struct AppSession<'w> {
    pub vm: Vm<'w>,
    pub manifest: Manifest,
    pub activity_class: String,
    pub activity: Value,
    lifecycle: LifecycleState,
    rooted: Vec<usize>,
}

fn fault_to_string(vm: &Vm, f: Fault) -> String {
    match f {
        Fault::Exc(v) => {
            let (class, detail) = match &v {
                Value::Object(o) => {
                    let ob = o.borrow();
                    (ob.class.clone(), ob.fields.get("detailMessage").cloned())
                }
                other => (format!("{other:?}"), None),
            };
            let message = match detail {
                Some(Value::Null) | None => None,
                Some(d) => Some(vm.value_text(&d)),
            };
            let mut text = match message {
                Some(m) if !m.is_empty() => format!("uncaught exception {class}: {m}"),
                _ => format!("uncaught exception {class}"),
            };
            for frame in vm.exception_stack_frames(&v) {
                text.push_str("\n\tat ");
                text.push_str(&frame);
            }
            text
        }
        Fault::Err(e) => e,
    }
}

fn call(
    vm: &mut Vm,
    class: &str,
    name: &str,
    proto: &str,
    args: &[Value],
) -> Result<Option<Value>, String> {
    let r = vm.call_method(class, name, proto, args);
    r.map_err(|f| fault_to_string(vm, f))
}

fn new_object(vm: &mut Vm, desc: &str) -> Result<Value, String> {
    let r = vm.new_object(desc);
    r.map_err(|f| fault_to_string(vm, f))
}

fn new_bundle(vm: &mut Vm) -> Result<Value, String> {
    let bundle = new_object(vm, "Landroid/os/Bundle;")?;
    call(vm, "Landroid/os/Bundle;", "<init>", "()V", &[bundle.clone()])?;
    Ok(bundle)
}

fn class_of(v: &Value) -> Option<String> {
    match v {
        Value::Object(o) => Some(o.borrow().class.clone()),
        _ => None,
    }
}

fn is_true(v: Option<Value>) -> bool {
    matches!(v, Some(Value::Int(i)) if i != 0)
}

/// Serialize a live `android.os.Bundle` in `vm` to an owned snapshot.
fn bundle_to_state(vm: &mut Vm, bundle: &Value) -> Result<SavedState, String> {
    let keys = call(
        vm,
        "Landroid/os/BaseBundle;",
        "keySet",
        "()Ljava/util/Set;",
        &[bundle.clone()],
    )?
    .ok_or_else(|| "Bundle.keySet() returned null".to_string())?;
    let keys_class = class_of(&keys).ok_or_else(|| "Bundle.keySet() is not an object".to_string())?;
    let it = call(
        vm,
        &keys_class,
        "iterator",
        "()Ljava/util/Iterator;",
        &[keys],
    )?
    .ok_or_else(|| "Set.iterator() returned null".to_string())?;
    let it_class = class_of(&it).ok_or_else(|| "Set.iterator() is not an object".to_string())?;

    let mut state = SavedState::new();
    while is_true(call(vm, &it_class, "hasNext", "()Z", &[it.clone()])?) {
        let key_val = call(
            vm,
            &it_class,
            "next",
            "()Ljava/lang/Object;",
            &[it.clone()],
        )?
        .ok_or_else(|| "Iterator.next() returned null".to_string())?;
        let key = vm.value_text(&key_val);
        let val = call(
            vm,
            "Landroid/os/BaseBundle;",
            "get",
            "(Ljava/lang/String;)Ljava/lang/Object;",
            &[bundle.clone(), key_val],
        )?
        .unwrap_or(Value::Null);
        if let Some(saved) = value_to_saved(vm, &val)? {
            state.insert(key, saved);
        }
    }
    Ok(state)
}

fn value_to_saved(vm: &mut Vm, v: &Value) -> Result<Option<SavedValue>, String> {
    let out = match v {
        Value::Null => return Ok(None),
        Value::Int(i) => SavedValue::Int(*i),
        Value::Long(l) => SavedValue::Long(*l),
        Value::Float(f) => SavedValue::Float(*f),
        Value::Double(d) => SavedValue::Double(*d),
        Value::Object(o) => {
            let (class, string) = {
                let b = o.borrow();
                (b.class.clone(), b.string.clone())
            };
            if let Some(s) = string {
                return Ok(Some(SavedValue::String(s)));
            }
            match class.as_str() {
                "Landroid/os/Bundle;" => SavedValue::Bundle(bundle_to_state(vm, v)?),
                "Ljava/lang/Boolean;" | "Ljava/lang/Integer;" | "Ljava/lang/Long;"
                | "Ljava/lang/Float;" | "Ljava/lang/Double;" => {
                    let raw = boxed_value(vm, v)?;
                    match (class.as_str(), raw) {
                        ("Ljava/lang/Boolean;", SavedValue::Int(i)) => SavedValue::Bool(i != 0),
                        ("Ljava/lang/Integer;", SavedValue::Int(i)) => SavedValue::Int(i),
                        ("Ljava/lang/Long;", SavedValue::Long(l)) => SavedValue::Long(l),
                        ("Ljava/lang/Float;", SavedValue::Float(f)) => SavedValue::Float(f),
                        ("Ljava/lang/Double;", SavedValue::Double(d)) => SavedValue::Double(d),
                        (_, other) => {
                            return Err(format!(
                                "boxed value of type {class} has unexpected payload {other:?}"
                            ))
                        }
                    }
                }
                other => {
                    return Err(format!(
                        "unsupported saved state value type {other} for key"
                    ))
                }
            }
        }
    };
    Ok(Some(out))
}

fn boxed_value(vm: &mut Vm, v: &Value) -> Result<SavedValue, String> {
    let inner = vm
        .get_object_field(v, "value")
        .ok_or_else(|| format!("boxed value {} has no 'value' field", vm.value_text(v)))?;
    match inner {
        Value::Int(i) => Ok(SavedValue::Int(i)),
        Value::Long(l) => Ok(SavedValue::Long(l)),
        Value::Float(f) => Ok(SavedValue::Float(f)),
        Value::Double(d) => Ok(SavedValue::Double(d)),
        other => Err(format!("boxed value has unexpected payload {other:?}")),
    }
}

/// Rebuild a live `android.os.Bundle` in `vm` from an owned snapshot.
fn state_to_bundle(vm: &mut Vm, state: &SavedState) -> Result<Value, String> {
    let bundle = new_bundle(vm)?;
    populate_bundle(vm, &bundle, state)?;
    Ok(bundle)
}

fn populate_bundle(vm: &mut Vm, bundle: &Value, state: &SavedState) -> Result<(), String> {
    for (key, value) in state.iter() {
        let key_val = vm.make_string(key.clone());
        match value {
            SavedValue::String(s) => {
                let val = vm.make_string(s.clone());
                call(
                    vm,
                    "Landroid/os/BaseBundle;",
                    "putString",
                    "(Ljava/lang/String;Ljava/lang/String;)V",
                    &[bundle.clone(), key_val, val],
                )?;
            }
            SavedValue::Int(i) => {
                call(
                    vm,
                    "Landroid/os/BaseBundle;",
                    "putInt",
                    "(Ljava/lang/String;I)V",
                    &[bundle.clone(), key_val, Value::Int(*i)],
                )?;
            }
            SavedValue::Long(l) => {
                call(
                    vm,
                    "Landroid/os/BaseBundle;",
                    "putLong",
                    "(Ljava/lang/String;J)V",
                    &[bundle.clone(), key_val, Value::Long(*l)],
                )?;
            }
            SavedValue::Float(f) => {
                call(
                    vm,
                    "Landroid/os/BaseBundle;",
                    "putFloat",
                    "(Ljava/lang/String;F)V",
                    &[bundle.clone(), key_val, Value::Float(*f)],
                )?;
            }
            SavedValue::Double(d) => {
                call(
                    vm,
                    "Landroid/os/BaseBundle;",
                    "putDouble",
                    "(Ljava/lang/String;D)V",
                    &[bundle.clone(), key_val, Value::Double(*d)],
                )?;
            }
            SavedValue::Bool(b) => {
                call(
                    vm,
                    "Landroid/os/BaseBundle;",
                    "putBoolean",
                    "(Ljava/lang/String;Z)V",
                    &[bundle.clone(), key_val, Value::Int(if *b { 1 } else { 0 })],
                )?;
            }
            SavedValue::Bundle(inner) => {
                let inner_bundle = state_to_bundle(vm, inner)?;
                call(
                    vm,
                    "Landroid/os/BaseBundle;",
                    "putBundle",
                    "(Ljava/lang/String;Landroid/os/Bundle;)V",
                    &[bundle.clone(), key_val, inner_bundle],
                )?;
            }
        }
    }
    Ok(())
}

fn intent_extras_bundle(vm: &mut Vm, intent: &Value) -> Result<Value, String> {
    if let Some(bundle @ Value::Object(_)) = vm.get_object_field(intent, "extras") {
        return Ok(bundle);
    }
    let bundle = new_bundle(vm)?;
    vm.field_set(intent, "extras", bundle.clone());
    Ok(bundle)
}

/// Build an `android.content.Intent` and populate it with `extras`. String
/// extras go through `Intent.putExtra(String,String)`; the other value kinds
/// are written into the Intent's `extras` Bundle directly because the stub
/// Intent only exposes the string overload.
fn build_intent(vm: &mut Vm, extras: &IntentExtras) -> Result<Value, String> {
    let intent = new_object(vm, "Landroid/content/Intent;")?;
    call(
        vm,
        "Landroid/content/Intent;",
        "<init>",
        "()V",
        &[intent.clone()],
    )?;
    let action = vm.make_string("android.intent.action.MAIN".to_string());
    call(
        vm,
        "Landroid/content/Intent;",
        "setAction",
        "(Ljava/lang/String;)Landroid/content/Intent;",
        &[intent.clone(), action],
    )?;
    let category = vm.make_string("android.intent.category.LAUNCHER".to_string());
    call(
        vm,
        "Landroid/content/Intent;",
        "addCategory",
        "(Ljava/lang/String;)Landroid/content/Intent;",
        &[intent.clone(), category],
    )?;
    for (key, value) in extras.iter() {
        let key_val = vm.make_string(key.clone());
        match value {
            ExtraValue::String(s) => {
                let s_val = vm.make_string(s.clone());
                call(
                    vm,
                    "Landroid/content/Intent;",
                    "putExtra",
                    "(Ljava/lang/String;Ljava/lang/String;)Landroid/content/Intent;",
                    &[intent.clone(), key_val, s_val],
                )?;
            }
            ExtraValue::Int(i) => {
                let bundle = intent_extras_bundle(vm, &intent)?;
                call(
                    vm,
                    "Landroid/os/BaseBundle;",
                    "putInt",
                    "(Ljava/lang/String;I)V",
                    &[bundle, key_val, Value::Int(*i)],
                )?;
            }
            ExtraValue::Bool(b) => {
                let bundle = intent_extras_bundle(vm, &intent)?;
                call(
                    vm,
                    "Landroid/os/BaseBundle;",
                    "putBoolean",
                    "(Ljava/lang/String;Z)V",
                    &[bundle, key_val, Value::Int(if *b { 1 } else { 0 })],
                )?;
            }
            ExtraValue::Long(l) => {
                let bundle = intent_extras_bundle(vm, &intent)?;
                call(
                    vm,
                    "Landroid/os/BaseBundle;",
                    "putLong",
                    "(Ljava/lang/String;J)V",
                    &[bundle, key_val, Value::Long(*l)],
                )?;
            }
        }
    }
    Ok(intent)
}

impl<'w> AppSession<'w> {
    pub fn launch(apk_path: &Path, out: &'w mut dyn Write) -> Result<AppSession<'w>, String> {
        Self::launch_inner(apk_path, out, StateInput::FreshBundle, None)
    }

    /// Launch with an `android.content.Intent` carrying `extras`. The Intent
    /// is installed on the Activity before `onCreate`, so `getIntent()` returns
    /// it from the first lifecycle callback.
    pub fn launch_with_intent(
        apk_path: &Path,
        out: &'w mut dyn Write,
        extras: IntentExtras,
    ) -> Result<AppSession<'w>, String> {
        Self::launch_inner(apk_path, out, StateInput::FreshBundle, Some(extras))
    }

    /// Launch with an explicit `savedInstanceState`: `None` passes Java `null`
    /// (cold start), `Some(state)` restores an owned [`SavedState`] produced
    /// by a previous [`AppSession::save_state`], possibly from a different VM.
    pub fn launch_with_state(
        apk_path: &Path,
        out: &'w mut dyn Write,
        saved_state: Option<SavedState>,
    ) -> Result<AppSession<'w>, String> {
        Self::launch_inner(apk_path, out, StateInput::Saved(saved_state), None)
    }

    fn launch_inner(
        apk_path: &Path,
        out: &'w mut dyn Write,
        state: StateInput,
        intent_extras: Option<IntentExtras>,
    ) -> Result<AppSession<'w>, String> {
        let apk = Apk::load(apk_path)?;
        let manifest = apk.manifest.clone();
        let mut dexes = Dex::parse_container(STUB_DEX)?;
        let app_dexes = apk.load_dexes()?;
        if app_dexes.is_empty() {
            return Err("apk contains no classes.dex".into());
        }
        dexes.extend(app_dexes);
        let activity_name = manifest
            .main_activity
            .clone()
            .ok_or_else(|| "no MAIN/LAUNCHER activity in manifest".to_string())?;
        let mut vm = Vm::new(dexes, out);
        let resources = if apk.has_resources {
            apk.read("resources.arsc")
                .ok()
                .and_then(|bytes| crate::res::parse_arsc(&bytes).ok())
        } else {
            None
        };
        vm.attach_apk(apk);
        vm.attach_manifest(manifest.clone());
        if let Some(resources) = resources {
            vm.attach_resources(resources);
        }
        let desc = format!("L{};", activity_name.replace('.', "/"));
        let mut activity_class = desc;
        let mut activity = new_activity(&mut vm, &activity_class, &manifest.package)?;
        let mut rooted = Vec::new();
        root_value_in(&mut vm, &mut rooted, &activity);

        // Every launch carries the standard MAIN/LAUNCHER Intent, matching
        // what Android delivers to a launcher Activity.
        let extras = intent_extras.unwrap_or_default();
        let intent = build_intent(&mut vm, &extras)?;
        root_value_in(&mut vm, &mut rooted, &intent);
        call(
            &mut vm,
            &activity_class,
            "setIntent",
            "(Landroid/content/Intent;)V",
            &[activity.clone(), intent],
        )?;

        let state_arg = match state {
            StateInput::FreshBundle => Some(new_bundle(&mut vm)?),
            StateInput::Saved(None) => None,
            StateInput::Saved(Some(saved)) => Some(state_to_bundle(&mut vm, &saved)?),
        };
        if let Some(bundle) = &state_arg {
            root_value_in(&mut vm, &mut rooted, bundle);
        }
        let state_value = state_arg.unwrap_or(Value::Null);

        // Lifecycle ordering: each step is only reached once the previous
        // callback returned successfully, so onStart/onResume never run when
        // onCreate threw.
        call(
            &mut vm,
            &activity_class,
            "onCreate",
            "(Landroid/os/Bundle;)V",
            &[activity.clone(), state_value],
        )?;
        call(&mut vm, &activity_class, "onStart", "()V", &[activity.clone()])?;
        call(&mut vm, &activity_class, "onResume", "()V", &[activity.clone()])?;

        // Follow in-app `startActivity(Intent)` trampolines (a launcher
        // Activity that immediately forwards to the real Activity).
        for _ in 0..8 {
            let Some((class_name, next_intent)) = vm.take_pending_launch() else {
                break;
            };
            let next_desc = format!("L{};", class_name.replace('.', "/"));
            if !vm.has_class(&next_desc) {
                break;
            }
            root_value_in(&mut vm, &mut rooted, &next_intent);
            let next = new_activity(&mut vm, &next_desc, &manifest.package)?;
            root_value_in(&mut vm, &mut rooted, &next);
            call(
                &mut vm,
                &next_desc,
                "setIntent",
                "(Landroid/content/Intent;)V",
                &[next.clone(), next_intent],
            )?;
            let bundle = new_bundle(&mut vm)?;
            root_value_in(&mut vm, &mut rooted, &bundle);
            call(
                &mut vm,
                &next_desc,
                "onCreate",
                "(Landroid/os/Bundle;)V",
                &[next.clone(), bundle],
            )?;
            call(&mut vm, &next_desc, "onStart", "()V", &[next.clone()])?;
            call(&mut vm, &next_desc, "onResume", "()V", &[next.clone()])?;
            activity = next;
            activity_class = next_desc;
        }

        Ok(AppSession {
            vm,
            manifest,
            activity_class,
            activity,
            lifecycle: LifecycleState::Resumed,
            rooted,
        })
    }

    pub fn lifecycle_state(&self) -> LifecycleState {
        self.lifecycle
    }

    fn root_value(&mut self, v: &Value) {
        let id = object_id(v);
        if !self.rooted.contains(&id) {
            self.rooted.push(id);
            self.vm.add_root(v);
        }
    }

    pub fn find_view(&mut self, id: i32) -> Result<Value, String> {
        if self.lifecycle == LifecycleState::Destroyed {
            return Err("activity is destroyed".into());
        }
        let v = call(
            &mut self.vm,
            &self.activity_class,
            "findViewById",
            "(I)Landroid/view/View;",
            &[self.activity.clone(), Value::Int(id)],
        )?;
        match v {
            Some(v @ Value::Object(_)) => {
                self.root_value(&v);
                Ok(v)
            }
            _ => Err(format!("view {id} not found")),
        }
    }

    pub fn click(&mut self, id: i32) -> Result<(), String> {
        let view = self.find_view(id)?;
        let cls = match &view {
            Value::Object(o) => o.borrow().class.clone(),
            _ => return Err("view is not an object".into()),
        };
        call(&mut self.vm, &cls, "performClick", "()Z", &[view])?;
        Ok(())
    }

    pub fn text_of(&mut self, id: i32) -> Result<String, String> {
        let view = self.find_view(id)?;
        let v = call(
            &mut self.vm,
            "Landroid/widget/TextView;",
            "getText",
            "()Ljava/lang/String;",
            &[view],
        )?;
        Ok(match v {
            Some(v) => self.vm.value_text(&v),
            None => String::new(),
        })
    }

    /// Drive `onSaveInstanceState` into a fresh `Bundle` and capture its
    /// contents as an owned, VM-independent [`SavedState`]. The result can be
    /// passed to [`AppSession::launch_with_state`] (including on a different
    /// `AppSession` / `Vm`).
    pub fn save_state(&mut self) -> Result<SavedState, String> {
        if self.lifecycle == LifecycleState::Destroyed {
            return Err("cannot save state: activity is destroyed".into());
        }
        let bundle = new_bundle(&mut self.vm)?;
        self.root_value(&bundle);
        call(
            &mut self.vm,
            &self.activity_class,
            "onSaveInstanceState",
            "(Landroid/os/Bundle;)V",
            &[self.activity.clone(), bundle.clone()],
        )?;
        bundle_to_state(&mut self.vm, &bundle)
    }

    pub fn pause(&mut self) -> Result<(), String> {
        match self.lifecycle {
            LifecycleState::Created => return Err("cannot pause before onStart".into()),
            LifecycleState::Destroyed => return Err("cannot pause: activity is destroyed".into()),
            LifecycleState::Stopped => return Ok(()),
            _ => {}
        }
        let activity = self.activity.clone();
        if self.lifecycle == LifecycleState::Resumed {
            call(
                &mut self.vm,
                &self.activity_class,
                "onPause",
                "()V",
                &[activity.clone()],
            )?;
            self.lifecycle = LifecycleState::Paused;
        }
        if matches!(self.lifecycle, LifecycleState::Started | LifecycleState::Paused) {
            call(
                &mut self.vm,
                &self.activity_class,
                "onStop",
                "()V",
                &[activity],
            )?;
            self.lifecycle = LifecycleState::Stopped;
        }
        Ok(())
    }

    pub fn destroy(&mut self) -> Result<(), String> {
        if self.lifecycle == LifecycleState::Destroyed {
            return Ok(());
        }
        call(
            &mut self.vm,
            &self.activity_class,
            "onDestroy",
            "()V",
            &[self.activity.clone()],
        )?;
        self.lifecycle = LifecycleState::Destroyed;
        Ok(())
    }
}

fn object_id(v: &Value) -> usize {
    match v {
        Value::Object(o) => Rc::as_ptr(o) as usize,
        _ => 0,
    }
}

fn new_activity(vm: &mut Vm, desc: &str, package: &str) -> Result<Value, String> {
    let activity = new_object(vm, desc)?;
    call(vm, desc, "<init>", "()V", &[activity.clone()])?;
    vm.set_string_field(
        &activity,
        "Landroid/content/Context;->packageName:Ljava/lang/String;",
        package,
    );
    Ok(activity)
}

fn root_value_in(vm: &mut Vm, rooted: &mut Vec<usize>, v: &Value) {
    let id = object_id(v);
    if !rooted.contains(&id) {
        rooted.push(id);
        vm.add_root(v);
    }
}

enum StateInput {
    FreshBundle,
    Saved(Option<SavedState>),
}
