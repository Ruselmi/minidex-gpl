// SPDX-License-Identifier: GPL-3.0-or-later
use minidex_runtime::activity_stack::{
    ActivityInfo, ActivityStack, ComponentName, Intent, LaunchMode, LifecycleEvent,
    LifecycleEventRecord, StackError, FLAG_ACTIVITY_CLEAR_TOP, FLAG_ACTIVITY_NEW_TASK,
    FLAG_ACTIVITY_SINGLE_TOP, RESULT_CANCELED, RESULT_FIRST_USER, RESULT_OK,
};
use minidex_runtime::android::{ExtraValue, LifecycleState, SavedState, SavedValue};

const PKG: &str = "com.example.stack";

fn comp(class: &str) -> ComponentName {
    ComponentName::new(PKG, format!("{PKG}.{class}"))
}

fn main_activity() -> ComponentName {
    comp("MainActivity")
}

fn detail_activity() -> ComponentName {
    comp("DetailActivity")
}

fn settings_activity() -> ComponentName {
    comp("SettingsActivity")
}

fn gallery_activity() -> ComponentName {
    comp("GalleryActivity")
}

fn intent(target: &ComponentName) -> Intent {
    Intent::for_component(target.clone())
}

fn short(component: &ComponentName) -> &str {
    component
        .class
        .rsplit('.')
        .next()
        .unwrap_or(component.class.as_str())
}

fn log(events: &[LifecycleEventRecord]) -> Vec<String> {
    events
        .iter()
        .map(|r| format!("{}:{}", short(&r.component), r.name()))
        .collect()
}

fn take(stack: &mut ActivityStack) -> Vec<String> {
    let events = stack.take_events();
    log(&events)
}

fn result_event(events: &[LifecycleEventRecord]) -> (i32, i32, Option<Intent>) {
    for record in events {
        if let LifecycleEvent::OnActivityResult {
            request_code,
            result_code,
            data,
        } = &record.event
        {
            return (*request_code, *result_code, data.clone());
        }
    }
    panic!("no onActivityResult event in {events:?}");
}

#[test]
fn launch_creates_task_and_runs_create_start_resume() {
    let mut stack = ActivityStack::new();
    assert!(stack.is_empty());
    assert_eq!(stack.launch(intent(&main_activity())), Ok(1));
    let events = stack.take_events();
    assert_eq!(
        log(&events),
        ["MainActivity:onCreate", "MainActivity:onStart", "MainActivity:onResume"]
    );
    match &events[0].event {
        LifecycleEvent::OnCreate { saved_state } => assert!(saved_state.is_none()),
        other => panic!("unexpected first event {other:?}"),
    }
    assert_eq!(events[0].instance_id, 1);
    assert_eq!(events[0].task_id, 1);

    let top = stack.top().unwrap();
    assert_eq!(top.instance_id, 1);
    assert_eq!(top.task_id, 1);
    assert_eq!(top.component, main_activity());
    assert_eq!(top.state, LifecycleState::Resumed);
    assert_eq!(top.task_affinity, PKG);
    assert_eq!(top.launch_mode, LaunchMode::Standard);
    assert_eq!(stack.task_count(), 1);
    assert_eq!(stack.activity_count(), 1);
    assert_eq!(stack.current_task().unwrap().affinity, PKG);
}

#[test]
fn start_activity_pauses_caller_starts_target_then_stops_caller() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    take(&mut stack);
    let detail_id = stack
        .start_activity(main_id, intent(&detail_activity()))
        .unwrap();
    assert_eq!(
        take(&mut stack),
        [
            "MainActivity:onPause",
            "DetailActivity:onCreate",
            "DetailActivity:onStart",
            "DetailActivity:onResume",
            "MainActivity:onStop",
        ]
    );
    assert_eq!(stack.activity(main_id).unwrap().state, LifecycleState::Stopped);
    assert_eq!(stack.activity(detail_id).unwrap().state, LifecycleState::Resumed);
    assert_eq!(stack.top().unwrap().instance_id, detail_id);
    assert_eq!(stack.task_count(), 1);
    assert_eq!(stack.current_task().unwrap().records.len(), 2);
    assert_eq!(
        stack
            .current_task()
            .unwrap()
            .records
            .iter()
            .map(|r| short(&r.component))
            .collect::<Vec<_>>(),
        ["MainActivity", "DetailActivity"]
    );

    // Let the helper-built stack finish cleanly too.
    assert_eq!(stack.back(), Ok(Some(detail_id)));
    assert_eq!(stack.top().unwrap().instance_id, main_id);
}

#[test]
fn intent_extras_and_action_handoff_to_started_activity() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let request = Intent::for_component(detail_activity())
        .put_string("item", "book-42")
        .put_int("count", 3)
        .put_bool("pinned", true)
        .put_long("stamp", 1_700_000_000_000)
        .set_action("com.example.stack.OPEN");
    let detail_id = stack.start_activity(main_id, request).unwrap();

    let record = stack.activity(detail_id).unwrap();
    assert_eq!(record.intent.action.as_deref(), Some("com.example.stack.OPEN"));
    assert_eq!(
        record.intent.get_extra("item"),
        Some(&ExtraValue::String("book-42".into()))
    );
    assert_eq!(record.intent.get_extra("count"), Some(&ExtraValue::Int(3)));
    assert_eq!(record.intent.get_extra("pinned"), Some(&ExtraValue::Bool(true)));
    assert_eq!(
        record.intent.get_extra("stamp"),
        Some(&ExtraValue::Long(1_700_000_000_000))
    );
    assert!(record.intent.get_extra("missing").is_none());

    // OnNewIntent handoff replaces the record's intent with the new extras.
    stack
        .declare(ActivityInfo::new(detail_activity()).with_launch_mode(LaunchMode::SingleTop));
    take(&mut stack);
    let again = stack
        .start_activity(detail_id, Intent::for_component(detail_activity()).put_int("count", 9))
        .unwrap();
    assert_eq!(again, detail_id);
    let events = stack.take_events();
    assert_eq!(log(&events), ["DetailActivity:onNewIntent"]);
    match &events[0].event {
        LifecycleEvent::OnNewIntent { intent } => {
            assert_eq!(intent.get_extra("count"), Some(&ExtraValue::Int(9)));
            assert!(intent.get_extra("item").is_none());
        }
        other => panic!("unexpected event {other:?}"),
    }
    assert_eq!(
        stack.activity(detail_id).unwrap().intent.get_extra("count"),
        Some(&ExtraValue::Int(9))
    );
    assert_eq!(stack.activity_count(), 2);
}

#[test]
fn start_activity_for_result_delivers_result_to_caller() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack
        .start_activity_for_result(
            main_id,
            Intent::for_component(detail_activity()).put_string("mode", "pick"),
            7,
        )
        .unwrap();
    let record = stack.activity(detail_id).unwrap();
    assert_eq!(record.request_code, Some(7));
    assert_eq!(record.caller, Some(main_id));
    assert_eq!(record.intent.get_extra("mode"), Some(&ExtraValue::String("pick".into())));
    take(&mut stack);

    let data = Intent::new().put_string("picked", "book-42").put_int("qty", 2);
    stack.set_result(detail_id, RESULT_OK, Some(data.clone())).unwrap();
    stack.finish_activity(detail_id).unwrap();
    let events = stack.take_events();
    assert_eq!(
        log(&events),
        [
            "DetailActivity:onPause",
            "DetailActivity:onStop",
            "DetailActivity:onDestroy",
            "MainActivity:onStart",
            "MainActivity:onActivityResult",
            "MainActivity:onResume",
        ]
    );
    let (request_code, result_code, result_data) = result_event(&events);
    assert_eq!(request_code, 7);
    assert_eq!(result_code, RESULT_OK);
    let result_data = result_data.expect("result intent");
    assert_eq!(
        result_data.get_extra("picked"),
        Some(&ExtraValue::String("book-42".into()))
    );
    assert_eq!(result_data.get_extra("qty"), Some(&ExtraValue::Int(2)));

    assert!(stack.activity(detail_id).is_none());
    assert_eq!(stack.activity_count(), 1);
    assert_eq!(stack.top().unwrap().instance_id, main_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);
    assert_eq!(stack.task_count(), 1);
}

#[test]
fn finish_without_set_result_reports_canceled() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack
        .start_activity_for_result(main_id, intent(&detail_activity()), 3)
        .unwrap();
    take(&mut stack);
    stack.finish_activity(detail_id).unwrap();
    let events = stack.take_events();
    let (request_code, result_code, data) = result_event(&events);
    assert_eq!(request_code, 3);
    assert_eq!(result_code, RESULT_CANCELED);
    assert!(data.is_none());
    assert_eq!(stack.top().unwrap().instance_id, main_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);
}

#[test]
fn back_cancels_pending_result_and_returns_to_caller() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack
        .start_activity_for_result(main_id, intent(&detail_activity()), 11)
        .unwrap();
    // Even an explicit result is overridden by the back button.
    stack
        .set_result(detail_id, RESULT_OK, Some(Intent::new().put_string("k", "v")))
        .unwrap();
    take(&mut stack);

    assert_eq!(stack.back(), Ok(Some(detail_id)));
    let events = stack.take_events();
    assert_eq!(
        log(&events),
        [
            "DetailActivity:onPause",
            "DetailActivity:onStop",
            "DetailActivity:onDestroy",
            "MainActivity:onStart",
            "MainActivity:onActivityResult",
            "MainActivity:onResume",
        ]
    );
    let (request_code, result_code, data) = result_event(&events);
    assert_eq!(request_code, 11);
    assert_eq!(result_code, RESULT_CANCELED);
    assert!(data.is_none());
    assert_eq!(stack.top().unwrap().instance_id, main_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);
}

#[test]
fn back_on_root_finishes_task_and_exposes_previous_task() {
    let mut stack = ActivityStack::new();
    stack.declare(
        ActivityInfo::new(settings_activity()).with_task_affinity("com.example.settings"),
    );
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let settings_id = stack
        .start_activity(
            main_id,
            Intent::for_component(settings_activity()).add_flags(FLAG_ACTIVITY_NEW_TASK),
        )
        .unwrap();
    take(&mut stack);
    assert_eq!(stack.task_count(), 2);
    assert_eq!(stack.top().unwrap().task_id, 2);
    assert_eq!(stack.activity(main_id).unwrap().state, LifecycleState::Stopped);

    // Task 2 holds only Settings; back destroys it and resumes Main in task 1.
    assert_eq!(stack.back(), Ok(Some(settings_id)));
    assert_eq!(
        take(&mut stack),
        [
            "SettingsActivity:onPause",
            "SettingsActivity:onStop",
            "SettingsActivity:onDestroy",
            "MainActivity:onStart",
            "MainActivity:onResume",
        ]
    );
    assert_eq!(stack.task_count(), 1);
    assert_eq!(stack.top().unwrap().instance_id, main_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);

    // Back on the last activity empties the stack.
    assert_eq!(stack.back(), Ok(Some(main_id)));
    assert!(stack.is_empty());
    assert_eq!(stack.back(), Ok(None));
    assert_eq!(take(&mut stack), ["MainActivity:onPause", "MainActivity:onStop", "MainActivity:onDestroy"]);
}

#[test]
fn back_on_empty_stack_returns_none() {
    let mut stack = ActivityStack::new();
    assert_eq!(stack.back(), Ok(None));
    assert!(stack.events().is_empty());
}

#[test]
fn single_top_reuses_top_instance_and_delivers_new_intent() {
    let mut stack = ActivityStack::new();
    let detail = detail_activity();
    stack.declare(ActivityInfo::new(detail.clone()).with_launch_mode(LaunchMode::SingleTop));
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack
        .start_activity(main_id, Intent::for_component(detail.clone()).put_int("page", 1))
        .unwrap();
    take(&mut stack);
    assert_eq!(stack.activity_count(), 2);

    let again = stack
        .start_activity(detail_id, Intent::for_component(detail.clone()).put_int("page", 2))
        .unwrap();
    assert_eq!(again, detail_id);
    let events = stack.take_events();
    assert_eq!(log(&events), ["DetailActivity:onNewIntent"]);
    match &events[0].event {
        LifecycleEvent::OnNewIntent { intent } => {
            assert_eq!(intent.get_extra("page"), Some(&ExtraValue::Int(2)));
        }
        other => panic!("unexpected event {other:?}"),
    }
    assert_eq!(stack.activity_count(), 2);
    assert_eq!(stack.top().unwrap().instance_id, detail_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);
    assert_eq!(
        stack.activity(detail_id).unwrap().intent.get_extra("page"),
        Some(&ExtraValue::Int(2))
    );
    // The paused/stopped caller was not touched by the reuse.
    assert_eq!(stack.activity(main_id).unwrap().state, LifecycleState::Stopped);
}

#[test]
fn single_top_creates_new_instance_when_target_is_not_on_top() {
    let mut stack = ActivityStack::new();
    let main = main_activity();
    stack.declare(ActivityInfo::new(main.clone()).with_launch_mode(LaunchMode::SingleTop));
    let main_id = stack.launch(intent(&main)).unwrap();
    let detail_id = stack.start_activity(main_id, intent(&detail_activity())).unwrap();
    take(&mut stack);

    // Main is singleTop, but Detail is on top of it, so a new Main is pushed.
    let main2 = stack.start_activity(detail_id, intent(&main)).unwrap();
    assert_ne!(main2, main_id);
    assert_eq!(
        take(&mut stack),
        [
            "DetailActivity:onPause",
            "MainActivity:onCreate",
            "MainActivity:onStart",
            "MainActivity:onResume",
            "DetailActivity:onStop",
        ]
    );
    assert_eq!(stack.activity_count(), 3);
    assert_eq!(
        stack
            .current_task()
            .unwrap()
            .records
            .iter()
            .map(|r| short(&r.component))
            .collect::<Vec<_>>(),
        ["MainActivity", "DetailActivity", "MainActivity"]
    );
    assert_eq!(stack.activity(main_id).unwrap().state, LifecycleState::Stopped);
}

#[test]
fn single_top_intent_flag_applies_to_standard_activity() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    take(&mut stack);
    let reopen = Intent::for_component(main_activity())
        .put_string("again", "yes")
        .add_flags(FLAG_ACTIVITY_SINGLE_TOP);
    let again = stack.start_activity(main_id, reopen).unwrap();
    assert_eq!(again, main_id);
    assert_eq!(take(&mut stack), ["MainActivity:onNewIntent"]);
    assert_eq!(
        stack.top().unwrap().intent.get_extra("again"),
        Some(&ExtraValue::String("yes".into()))
    );
    assert_eq!(stack.activity_count(), 1);
}

#[test]
fn single_task_reuses_instance_clears_activities_above_and_brings_task_front() {
    let mut stack = ActivityStack::new();
    let main = main_activity();
    stack.declare(ActivityInfo::new(main.clone()).with_launch_mode(LaunchMode::SingleTask));
    let main_id = stack.launch(intent(&main)).unwrap();
    let detail_id = stack.start_activity(main_id, intent(&detail_activity())).unwrap();
    take(&mut stack);

    // Launcher re-launches Main: Detail is cleared, Main gets onNewIntent.
    let again = stack
        .launch(Intent::for_component(main.clone()).put_string("from", "launcher"))
        .unwrap();
    assert_eq!(again, main_id);
    assert_eq!(
        take(&mut stack),
        [
            "DetailActivity:onPause",
            "DetailActivity:onStop",
            "DetailActivity:onDestroy",
            "MainActivity:onNewIntent",
            "MainActivity:onStart",
            "MainActivity:onResume",
        ]
    );
    assert!(stack.activity(detail_id).is_none());
    assert_eq!(stack.activity_count(), 1);
    assert_eq!(stack.task_count(), 1);
    assert_eq!(stack.top().unwrap().instance_id, main_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);
    assert_eq!(
        stack.top().unwrap().intent.get_extra("from"),
        Some(&ExtraValue::String("launcher".into()))
    );
}

#[test]
fn single_task_started_from_another_task_clears_above_and_returns_to_its_task() {
    let mut stack = ActivityStack::new();
    let settings = settings_activity();
    stack.declare(
        ActivityInfo::new(settings.clone())
            .with_launch_mode(LaunchMode::SingleTask)
            .with_task_affinity("com.example.settings"),
    );
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let settings_id = stack.start_activity(main_id, intent(&settings)).unwrap();
    take(&mut stack);
    assert_eq!(stack.task_count(), 2);
    assert_eq!(stack.top().unwrap().task_id, 2);

    let detail_id = stack.start_activity(settings_id, intent(&detail_activity())).unwrap();
    assert_eq!(stack.top().unwrap().task_id, 2);
    assert_eq!(
        stack.current_task().unwrap().records.iter().map(|r| short(&r.component)).collect::<Vec<_>>(),
        ["SettingsActivity", "DetailActivity"]
    );
    take(&mut stack);

    // Detail starts Settings again: Settings is singleTask, so Detail is cleared
    // and the existing Settings instance gets onNewIntent.
    let again = stack.start_activity(detail_id, intent(&settings)).unwrap();
    assert_eq!(again, settings_id);
    assert_eq!(
        take(&mut stack),
        [
            "DetailActivity:onPause",
            "DetailActivity:onStop",
            "DetailActivity:onDestroy",
            "SettingsActivity:onNewIntent",
            "SettingsActivity:onStart",
            "SettingsActivity:onResume",
        ]
    );
    assert_eq!(stack.top().unwrap().instance_id, settings_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);
    assert_eq!(stack.activity_count(), 2);
    assert_eq!(stack.activity(main_id).unwrap().state, LifecycleState::Stopped);
}

#[test]
fn single_task_reuses_task_with_matching_affinity_clearing_it_first() {
    let mut stack = ActivityStack::new();
    let settings = settings_activity();
    stack.declare(ActivityInfo::new(settings.clone()).with_launch_mode(LaunchMode::SingleTask));
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack.start_activity(main_id, intent(&detail_activity())).unwrap();
    take(&mut stack);

    // Settings has no instance yet but its default affinity matches task 1, so
    // that task is cleared and Settings becomes its root.
    let settings_id = stack.launch(intent(&settings)).unwrap();
    assert_eq!(
        take(&mut stack),
        [
            "DetailActivity:onPause",
            "DetailActivity:onStop",
            "DetailActivity:onDestroy",
            "MainActivity:onDestroy",
            "SettingsActivity:onCreate",
            "SettingsActivity:onStart",
            "SettingsActivity:onResume",
        ]
    );
    assert_eq!(stack.task_count(), 1);
    assert_eq!(stack.activity_count(), 1);
    assert_eq!(stack.top().unwrap().instance_id, settings_id);
    assert!(stack.activity(main_id).is_none());
    assert!(stack.activity(detail_id).is_none());
}

#[test]
fn single_instance_owns_its_task_and_keeps_other_activities_out() {
    let mut stack = ActivityStack::new();
    let main = main_activity();
    stack.declare(ActivityInfo::new(main.clone()).with_launch_mode(LaunchMode::SingleInstance));
    let main_id = stack.launch(intent(&main)).unwrap();
    assert_eq!(stack.task_count(), 1);
    assert!(stack.current_task().unwrap().single_instance);
    take(&mut stack);

    // An activity started from a singleInstance activity lands in its own task.
    let detail_id = stack.start_activity(main_id, intent(&detail_activity())).unwrap();
    assert_eq!(
        take(&mut stack),
        [
            "MainActivity:onPause",
            "DetailActivity:onCreate",
            "DetailActivity:onStart",
            "DetailActivity:onResume",
            "MainActivity:onStop",
        ]
    );
    assert_eq!(stack.task_count(), 2);
    assert_eq!(stack.top().unwrap().task_id, 2);
    assert_eq!(stack.activity(main_id).unwrap().task_id, 1);
    assert_eq!(stack.activity(detail_id).unwrap().task_id, 2);
    assert!(!stack.task(2).unwrap().single_instance);

    // Re-launching Main brings task 1 forward with onNewIntent; Detail stops.
    let again = stack.launch(Intent::for_component(main.clone()).put_int("n", 1)).unwrap();
    assert_eq!(again, main_id);
    assert_eq!(
        take(&mut stack),
        [
            "DetailActivity:onPause",
            "MainActivity:onNewIntent",
            "MainActivity:onStart",
            "MainActivity:onResume",
            "DetailActivity:onStop",
        ]
    );
    assert_eq!(stack.current_task().unwrap().task_id, 1);
    assert_eq!(stack.activity_count(), 2);
    assert_eq!(stack.activity(detail_id).unwrap().state, LifecycleState::Stopped);

    // Back from Main removes task 1 and resumes Detail's task.
    assert_eq!(stack.back(), Ok(Some(main_id)));
    assert_eq!(
        take(&mut stack),
        [
            "MainActivity:onPause",
            "MainActivity:onStop",
            "MainActivity:onDestroy",
            "DetailActivity:onStart",
            "DetailActivity:onResume",
        ]
    );
    assert_eq!(stack.task_count(), 1);
    assert_eq!(stack.top().unwrap().instance_id, detail_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);
}

#[test]
fn task_affinity_groups_new_task_launches() {
    let mut stack = ActivityStack::new();
    let main = main_activity();
    let gallery = gallery_activity();
    stack.declare(ActivityInfo::new(gallery.clone()).with_task_affinity("com.example.gallery"));
    let main_id = stack.launch(intent(&main)).unwrap();
    take(&mut stack);

    // Gallery has a different affinity: an external launch creates task 2.
    let gallery_id = stack.launch(intent(&gallery)).unwrap();
    assert_eq!(stack.task_count(), 2);
    assert_eq!(stack.task(1).unwrap().records.len(), 1);
    assert_eq!(stack.task(2).unwrap().affinity, "com.example.gallery");
    assert_eq!(stack.activity(gallery_id).unwrap().task_id, 2);
    assert_eq!(stack.activity(main_id).unwrap().state, LifecycleState::Stopped);
    take(&mut stack);

    // Starting Main with NEW_TASK finds task 1 by its default affinity and
    // pushes a new Main into it.
    let main2 = stack
        .start_activity(gallery_id, Intent::for_component(main.clone()).add_flags(FLAG_ACTIVITY_NEW_TASK))
        .unwrap();
    assert_eq!(
        take(&mut stack),
        [
            "GalleryActivity:onPause",
            "MainActivity:onCreate",
            "MainActivity:onStart",
            "MainActivity:onResume",
            "GalleryActivity:onStop",
        ]
    );
    assert_eq!(stack.task_count(), 2);
    assert_eq!(stack.activity(main2).unwrap().task_id, 1);
    assert_eq!(stack.task(1).unwrap().records.len(), 2);
    assert_eq!(stack.current_task().unwrap().task_id, 1);

    // A third external launch of Gallery reuses task 2 (affinity match).
    let gallery2 = stack.launch(intent(&gallery)).unwrap();
    assert_eq!(stack.task_count(), 2);
    assert_eq!(stack.activity(gallery2).unwrap().task_id, 2);
    assert_ne!(gallery_id, gallery2);
    assert_eq!(stack.task(2).unwrap().records.len(), 2);
    assert_eq!(stack.current_task().unwrap().task_id, 2);
}

#[test]
fn clear_top_finishes_activities_above_and_relaunches_standard_target() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack.start_activity(main_id, intent(&detail_activity())).unwrap();
    let settings_id = stack.start_activity(detail_id, intent(&settings_activity())).unwrap();
    take(&mut stack);
    assert_eq!(stack.activity_count(), 3);

    let reopen = Intent::for_component(detail_activity())
        .put_string("reset", "yes")
        .add_flags(FLAG_ACTIVITY_CLEAR_TOP);
    let reborn = stack.start_activity(settings_id, reopen).unwrap();
    assert_eq!(reborn, detail_id);
    assert_eq!(
        take(&mut stack),
        [
            "SettingsActivity:onPause",
            "SettingsActivity:onStop",
            "SettingsActivity:onDestroy",
            "DetailActivity:onDestroy",
            "DetailActivity:onCreate",
            "DetailActivity:onStart",
            "DetailActivity:onResume",
        ]
    );
    assert!(stack.activity(settings_id).is_none());
    assert_eq!(stack.activity_count(), 2);
    assert_eq!(stack.top().unwrap().instance_id, detail_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);
    assert_eq!(stack.top().unwrap().recreations, 1);
    assert_eq!(
        stack.top().unwrap().intent.get_extra("reset"),
        Some(&ExtraValue::String("yes".into()))
    );
    // Main below the target was not touched.
    assert_eq!(stack.activity(main_id).unwrap().state, LifecycleState::Stopped);
}

#[test]
fn clear_top_with_single_top_reuses_existing_instance_with_new_intent() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack.start_activity(main_id, intent(&detail_activity())).unwrap();
    let settings_id = stack.start_activity(detail_id, intent(&settings_activity())).unwrap();
    take(&mut stack);

    let reopen = Intent::for_component(detail_activity())
        .put_string("reset", "yes")
        .add_flags(FLAG_ACTIVITY_CLEAR_TOP | FLAG_ACTIVITY_SINGLE_TOP);
    let reused = stack.start_activity(settings_id, reopen).unwrap();
    assert_eq!(reused, detail_id);
    assert_eq!(
        take(&mut stack),
        [
            "SettingsActivity:onPause",
            "SettingsActivity:onStop",
            "SettingsActivity:onDestroy",
            "DetailActivity:onNewIntent",
            "DetailActivity:onStart",
            "DetailActivity:onResume",
        ]
    );
    assert_eq!(stack.activity_count(), 2);
    assert_eq!(stack.top().unwrap().instance_id, detail_id);
    assert_eq!(stack.top().unwrap().recreations, 0);
    assert_eq!(
        stack.top().unwrap().intent.get_extra("reset"),
        Some(&ExtraValue::String("yes".into()))
    );
    assert!(stack.activity(settings_id).is_none());
}

#[test]
fn clear_top_on_the_caller_itself_restarts_or_reuses_it() {
    // Without SINGLE_TOP the top Activity is destroyed and recreated.
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    take(&mut stack);
    let reopened = stack
        .start_activity(
            main_id,
            Intent::for_component(main_activity())
                .put_int("round", 2)
                .add_flags(FLAG_ACTIVITY_CLEAR_TOP),
        )
        .unwrap();
    assert_eq!(reopened, main_id);
    assert_eq!(
        take(&mut stack),
        [
            "MainActivity:onPause",
            "MainActivity:onStop",
            "MainActivity:onDestroy",
            "MainActivity:onCreate",
            "MainActivity:onStart",
            "MainActivity:onResume",
        ]
    );
    assert_eq!(stack.activity_count(), 1);
    assert_eq!(stack.top().unwrap().intent.get_extra("round"), Some(&ExtraValue::Int(2)));

    // With SINGLE_TOP it is just onNewIntent.
    let reused = stack
        .start_activity(
            main_id,
            Intent::for_component(main_activity())
                .put_int("round", 3)
                .add_flags(FLAG_ACTIVITY_CLEAR_TOP | FLAG_ACTIVITY_SINGLE_TOP),
        )
        .unwrap();
    assert_eq!(reused, main_id);
    assert_eq!(take(&mut stack), ["MainActivity:onNewIntent"]);
    assert_eq!(stack.top().unwrap().intent.get_extra("round"), Some(&ExtraValue::Int(3)));
}

#[test]
fn clear_top_without_target_in_task_starts_a_new_instance_on_top() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack.start_activity(main_id, intent(&detail_activity())).unwrap();
    take(&mut stack);

    let settings_id = stack
        .start_activity(
            detail_id,
            Intent::for_component(settings_activity()).add_flags(FLAG_ACTIVITY_CLEAR_TOP),
        )
        .unwrap();
    assert_eq!(
        take(&mut stack),
        [
            "DetailActivity:onPause",
            "SettingsActivity:onCreate",
            "SettingsActivity:onStart",
            "SettingsActivity:onResume",
            "DetailActivity:onStop",
        ]
    );
    assert_eq!(stack.activity_count(), 3);
    assert_eq!(stack.top().unwrap().instance_id, settings_id);
    assert_eq!(stack.activity(detail_id).unwrap().state, LifecycleState::Stopped);
}

#[test]
fn no_history_activity_finishes_when_covered() {
    let mut stack = ActivityStack::new();
    let main = main_activity();
    stack.declare(ActivityInfo::new(main.clone()).with_no_history(true));
    let main_id = stack.launch(intent(&main)).unwrap();
    take(&mut stack);

    let detail_id = stack.start_activity(main_id, intent(&detail_activity())).unwrap();
    assert_eq!(
        take(&mut stack),
        [
            "MainActivity:onPause",
            "DetailActivity:onCreate",
            "DetailActivity:onStart",
            "DetailActivity:onResume",
            "MainActivity:onStop",
            "MainActivity:onDestroy",
        ]
    );
    assert!(stack.activity(main_id).is_none());
    assert_eq!(stack.activity_count(), 1);
    assert_eq!(stack.top().unwrap().instance_id, detail_id);
    assert_eq!(stack.task_count(), 1);

    // Back from Detail leaves nothing: the noHistory root did not stay.
    assert_eq!(stack.back(), Ok(Some(detail_id)));
    assert!(stack.is_empty());
}

#[test]
fn no_history_activity_started_for_result_reports_canceled_once_exposed() {
    let mut stack = ActivityStack::new();
    let detail = detail_activity();
    stack.declare(ActivityInfo::new(detail.clone()).with_no_history(true));
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack.start_activity_for_result(main_id, intent(&detail), 5).unwrap();
    take(&mut stack);

    // Detail starts Settings: leaving the screen finishes Detail immediately, so
    // its canceled result waits on Main until Settings is gone.
    let settings_id = stack.start_activity(detail_id, intent(&settings_activity())).unwrap();
    assert_eq!(
        take(&mut stack),
        [
            "DetailActivity:onPause",
            "SettingsActivity:onCreate",
            "SettingsActivity:onStart",
            "SettingsActivity:onResume",
            "DetailActivity:onStop",
            "DetailActivity:onDestroy",
        ]
    );
    assert!(stack.activity(detail_id).is_none());
    assert_eq!(stack.activity_count(), 2);
    // Main is still stopped: the result is queued, not delivered yet.
    assert_eq!(stack.activity(main_id).unwrap().state, LifecycleState::Stopped);
    assert_eq!(stack.activity(main_id).unwrap().pending_results.len(), 1);

    assert_eq!(stack.back(), Ok(Some(settings_id)));
    let events = stack.take_events();
    assert_eq!(
        log(&events),
        [
            "SettingsActivity:onPause",
            "SettingsActivity:onStop",
            "SettingsActivity:onDestroy",
            "MainActivity:onStart",
            "MainActivity:onActivityResult",
            "MainActivity:onResume",
        ]
    );
    let (request_code, result_code, data) = result_event(&events);
    assert_eq!(request_code, 5);
    assert_eq!(result_code, RESULT_CANCELED);
    assert!(data.is_none());
    assert_eq!(stack.activity(main_id).unwrap().pending_results.len(), 0);
    assert_eq!(stack.activity(main_id).unwrap().state, LifecycleState::Resumed);
}

#[test]
fn result_routing_walks_back_up_a_chain_of_for_result_activities() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack
        .start_activity_for_result(main_id, intent(&detail_activity()), 10)
        .unwrap();
    let settings_id = stack
        .start_activity_for_result(detail_id, intent(&settings_activity()), 20)
        .unwrap();
    take(&mut stack);

    stack
        .set_result(
            settings_id,
            RESULT_OK,
            Some(Intent::new().put_string("from", "settings")),
        )
        .unwrap();
    stack.finish_activity(settings_id).unwrap();
    let events = stack.take_events();
    assert_eq!(
        log(&events),
        [
            "SettingsActivity:onPause",
            "SettingsActivity:onStop",
            "SettingsActivity:onDestroy",
            "DetailActivity:onStart",
            "DetailActivity:onActivityResult",
            "DetailActivity:onResume",
        ]
    );
    let (request_code, result_code, data) = result_event(&events);
    assert_eq!(request_code, 20);
    assert_eq!(result_code, RESULT_OK);
    assert_eq!(
        data.unwrap().get_extra("from"),
        Some(&ExtraValue::String("settings".into()))
    );
    assert_eq!(stack.top().unwrap().instance_id, detail_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);

    stack
        .set_result(detail_id, RESULT_FIRST_USER, None)
        .unwrap();
    stack.finish_activity(detail_id).unwrap();
    let events = stack.take_events();
    assert_eq!(
        log(&events),
        [
            "DetailActivity:onPause",
            "DetailActivity:onStop",
            "DetailActivity:onDestroy",
            "MainActivity:onStart",
            "MainActivity:onActivityResult",
            "MainActivity:onResume",
        ]
    );
    let (request_code, result_code, data) = result_event(&events);
    assert_eq!(request_code, 10);
    assert_eq!(result_code, RESULT_FIRST_USER);
    assert!(data.is_none());
    assert_eq!(stack.activity_count(), 1);
    assert_eq!(stack.top().unwrap().instance_id, main_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);
}

#[test]
fn finishing_a_background_activity_queues_result_until_caller_is_exposed() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack
        .start_activity_for_result(main_id, intent(&detail_activity()), 4)
        .unwrap();
    let settings_id = stack.start_activity(detail_id, intent(&settings_activity())).unwrap();
    take(&mut stack);

    stack
        .set_result(detail_id, RESULT_OK, Some(Intent::new().put_string("late", "yes")))
        .unwrap();
    // Detail is not the top Activity: only its own teardown runs now.
    stack.finish_activity(detail_id).unwrap();
    assert_eq!(take(&mut stack), ["DetailActivity:onDestroy"]);
    assert_eq!(stack.activity(detail_id), None);
    assert_eq!(stack.activity(main_id).unwrap().state, LifecycleState::Stopped);
    assert_eq!(stack.activity(main_id).unwrap().pending_results.len(), 1);
    assert_eq!(stack.top().unwrap().instance_id, settings_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);

    // Back from Settings exposes Main, which now receives Detail's result.
    assert_eq!(stack.back(), Ok(Some(settings_id)));
    let events = stack.take_events();
    assert_eq!(
        log(&events),
        [
            "SettingsActivity:onPause",
            "SettingsActivity:onStop",
            "SettingsActivity:onDestroy",
            "MainActivity:onStart",
            "MainActivity:onActivityResult",
            "MainActivity:onResume",
        ]
    );
    let (request_code, result_code, data) = result_event(&events);
    assert_eq!(request_code, 4);
    assert_eq!(result_code, RESULT_OK);
    assert_eq!(
        data.unwrap().get_extra("late"),
        Some(&ExtraValue::String("yes".into()))
    );
    assert_eq!(stack.activity_count(), 1);
    assert_eq!(stack.top().unwrap().instance_id, main_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);
}

#[test]
fn recreate_saves_and_restores_instance_state_in_place() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack
        .start_activity_for_result(main_id, intent(&detail_activity()), 1)
        .unwrap();
    take(&mut stack);

    let mut state = SavedState::new();
    state.insert("draft", SavedValue::String("hello".into()));
    state.insert("count", SavedValue::Int(3));
    stack.save_instance_state(detail_id, state.clone()).unwrap();
    let save_events = stack.take_events();
    assert_eq!(log(&save_events), ["DetailActivity:onSaveInstanceState"]);
    match &save_events[0].event {
        LifecycleEvent::OnSaveInstanceState { state: saved } => assert_eq!(saved, &state),
        other => panic!("unexpected event {other:?}"),
    }

    stack.recreate(detail_id).unwrap();
    let events = stack.take_events();
    assert_eq!(
        log(&events),
        [
            "DetailActivity:onPause",
            "DetailActivity:onStop",
            "DetailActivity:onDestroy",
            "DetailActivity:onCreate",
            "DetailActivity:onStart",
            "DetailActivity:onRestoreInstanceState",
            "DetailActivity:onResume",
        ]
    );
    match &events[3].event {
        LifecycleEvent::OnCreate { saved_state } => {
            assert_eq!(saved_state.as_ref(), Some(&state));
        }
        other => panic!("unexpected event {other:?}"),
    }
    match &events[5].event {
        LifecycleEvent::OnRestoreInstanceState { state: restored } => {
            assert_eq!(restored, &state);
        }
        other => panic!("unexpected event {other:?}"),
    }

    // The record keeps its slot, id, task and caller links.
    let top = stack.top().unwrap();
    assert_eq!(top.instance_id, detail_id);
    assert_eq!(top.task_id, 1);
    assert_eq!(top.state, LifecycleState::Resumed);
    assert_eq!(top.recreations, 1);
    assert_eq!(top.saved_state.as_ref(), Some(&state));
    assert_eq!(top.request_code, Some(1));
    assert_eq!(top.caller, Some(main_id));
    assert_eq!(stack.activity_count(), 2);
    assert_eq!(stack.activity(main_id).unwrap().state, LifecycleState::Stopped);

    // Result routing still works after the recreation.
    stack
        .set_result(detail_id, RESULT_OK, Some(Intent::new().put_string("after", "recreate")))
        .unwrap();
    stack.finish_activity(detail_id).unwrap();
    let events = stack.take_events();
    assert_eq!(
        log(&events),
        [
            "DetailActivity:onPause",
            "DetailActivity:onStop",
            "DetailActivity:onDestroy",
            "MainActivity:onStart",
            "MainActivity:onActivityResult",
            "MainActivity:onResume",
        ]
    );
    let (request_code, result_code, data) = result_event(&events);
    assert_eq!(request_code, 1);
    assert_eq!(result_code, RESULT_OK);
    assert_eq!(
        data.unwrap().get_extra("after"),
        Some(&ExtraValue::String("recreate".into()))
    );
    assert_eq!(stack.top().unwrap().instance_id, main_id);
}

#[test]
fn recreate_without_saved_state_auto_saves_empty_bundle() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    take(&mut stack);

    stack.recreate(main_id).unwrap();
    let events = stack.take_events();
    assert_eq!(
        log(&events),
        [
            "MainActivity:onPause",
            "MainActivity:onSaveInstanceState",
            "MainActivity:onStop",
            "MainActivity:onDestroy",
            "MainActivity:onCreate",
            "MainActivity:onStart",
            "MainActivity:onRestoreInstanceState",
            "MainActivity:onResume",
        ]
    );
    match &events[1].event {
        LifecycleEvent::OnSaveInstanceState { state } => assert!(state.is_empty()),
        other => panic!("unexpected event {other:?}"),
    }
    match &events[4].event {
        LifecycleEvent::OnCreate { saved_state } => {
            assert_eq!(saved_state.as_ref(), Some(&SavedState::new()));
        }
        other => panic!("unexpected event {other:?}"),
    }
    match &events[6].event {
        LifecycleEvent::OnRestoreInstanceState { state } => assert!(state.is_empty()),
        other => panic!("unexpected event {other:?}"),
    }
    let top = stack.top().unwrap();
    assert_eq!(top.instance_id, main_id);
    assert_eq!(top.state, LifecycleState::Resumed);
    assert_eq!(top.recreations, 1);
    assert_eq!(top.saved_state.as_ref(), Some(&SavedState::new()));
}

#[test]
fn configuration_change_recreates_every_activity_and_keeps_one_resumed() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let detail_id = stack.start_activity(main_id, intent(&detail_activity())).unwrap();
    let mut main_state = SavedState::new();
    main_state.insert("label", SavedValue::String("main".into()));
    stack.save_instance_state(main_id, main_state.clone()).unwrap();
    take(&mut stack);

    stack.recreate_all();
    let events = stack.take_events();
    assert_eq!(
        log(&events),
        [
            // Background Main (stopped) is recreated and left stopped.
            "MainActivity:onDestroy",
            "MainActivity:onCreate",
            "MainActivity:onStart",
            "MainActivity:onRestoreInstanceState",
            "MainActivity:onStop",
            // Resumed Detail is recreated with a fresh empty save/restore.
            "DetailActivity:onPause",
            "DetailActivity:onSaveInstanceState",
            "DetailActivity:onStop",
            "DetailActivity:onDestroy",
            "DetailActivity:onCreate",
            "DetailActivity:onStart",
            "DetailActivity:onRestoreInstanceState",
            "DetailActivity:onResume",
        ]
    );
    match &events[1].event {
        LifecycleEvent::OnCreate { saved_state } => {
            assert_eq!(saved_state.as_ref(), Some(&main_state));
        }
        other => panic!("unexpected event {other:?}"),
    }

    assert_eq!(stack.activity_count(), 2);
    assert_eq!(stack.task_count(), 1);
    assert_eq!(stack.activity(main_id).unwrap().state, LifecycleState::Stopped);
    assert_eq!(stack.activity(main_id).unwrap().recreations, 1);
    let top = stack.top().unwrap();
    assert_eq!(top.instance_id, detail_id);
    assert_eq!(top.state, LifecycleState::Resumed);
    assert_eq!(top.recreations, 1);
    let resumed: Vec<u64> = stack
        .tasks()
        .iter()
        .flat_map(|t| t.records.iter())
        .filter(|r| r.state == LifecycleState::Resumed)
        .map(|r| r.instance_id)
        .collect();
    assert_eq!(resumed, [detail_id]);
}

#[test]
fn snapshot_roundtrip_preserves_state_and_continues_operations() {
    let mut stack = ActivityStack::new();
    let main = main_activity();
    stack.declare(ActivityInfo::new(main.clone()).with_launch_mode(LaunchMode::SingleTask));
    let main_id = stack.launch(intent(&main)).unwrap();
    let detail_id = stack
        .start_activity_for_result(
            main_id,
            Intent::for_component(detail_activity()).put_string("mode", "edit"),
            7,
        )
        .unwrap();
    let mut saved = SavedState::new();
    saved.insert("draft", SavedValue::String("hello".into()));
    stack.save_instance_state(detail_id, saved.clone()).unwrap();
    take(&mut stack);

    let snapshot = stack.snapshot();
    assert_eq!(snapshot.tasks.len(), 1);
    assert_eq!(snapshot.tasks[0].records.len(), 2);

    let mut restored = ActivityStack::from_snapshot(snapshot.clone());
    assert!(restored.events().is_empty());
    assert_eq!(restored.snapshot(), snapshot);
    assert_eq!(restored.top().unwrap().instance_id, detail_id);
    assert_eq!(restored.top().unwrap().state, LifecycleState::Resumed);
    assert_eq!(
        restored.top().unwrap().intent.get_extra("mode"),
        Some(&ExtraValue::String("edit".into()))
    );
    assert_eq!(restored.activity(detail_id).unwrap().saved_state.as_ref(), Some(&saved));
    assert_eq!(restored.activity(detail_id).unwrap().request_code, Some(7));
    assert_eq!(restored.activity(detail_id).unwrap().caller, Some(main_id));

    // Declarations survive: Main is still singleTask in the restored stack.
    assert_eq!(
        restored.declared(&main).unwrap().launch_mode,
        LaunchMode::SingleTask
    );

    // Finishing Detail on the restored copy routes the result to Main.
    restored
        .set_result(detail_id, RESULT_OK, Some(Intent::new().put_string("reply", "done")))
        .unwrap();
    restored.finish_activity(detail_id).unwrap();
    let events = restored.take_events();
    assert_eq!(
        log(&events),
        [
            "DetailActivity:onPause",
            "DetailActivity:onStop",
            "DetailActivity:onDestroy",
            "MainActivity:onStart",
            "MainActivity:onActivityResult",
            "MainActivity:onResume",
        ]
    );
    let (request_code, result_code, data) = result_event(&events);
    assert_eq!(request_code, 7);
    assert_eq!(result_code, RESULT_OK);
    assert_eq!(
        data.unwrap().get_extra("reply"),
        Some(&ExtraValue::String("done".into()))
    );
    assert_eq!(restored.activity_count(), 1);
    assert_eq!(
        restored.start_activity(restored.top().unwrap().instance_id, intent(&detail_activity())),
        Ok(3)
    );

    // Re-launching Main on the restored stack reuses the singleTask instance.
    let events_before = restored.events().len();
    assert_eq!(restored.launch(intent(&main)), Ok(main_id));
    assert_eq!(
        log(&restored.events()[events_before..]),
        [
            "DetailActivity:onPause",
            "DetailActivity:onStop",
            "DetailActivity:onDestroy",
            "MainActivity:onNewIntent",
            "MainActivity:onStart",
            "MainActivity:onResume",
        ]
    );

    // The source stack was not modified by any restored-stack activity.
    assert_eq!(stack.activity_count(), 2);
    assert_eq!(stack.top().unwrap().instance_id, detail_id);
    assert_eq!(stack.top().unwrap().state, LifecycleState::Resumed);
}

#[test]
fn restore_snapshot_replaces_stack_and_clears_events() {
    let mut stack = ActivityStack::new();
    let main_id = stack.launch(intent(&main_activity())).unwrap();
    let snapshot = stack.snapshot();
    stack.launch(intent(&detail_activity())).unwrap();
    stack.take_events();
    assert_eq!(stack.activity_count(), 2);

    stack.restore_snapshot(snapshot.clone());
    assert!(stack.events().is_empty());
    assert_eq!(stack.snapshot(), snapshot);
    assert_eq!(stack.activity_count(), 1);
    assert_eq!(stack.top().unwrap().instance_id, main_id);
    // Id counters were restored too, so the next launch gets a fresh id.
    let next = stack.start_activity(main_id, intent(&detail_activity())).unwrap();
    assert_eq!(next, 2);
}

#[test]
fn launch_mode_names_and_component_formatting() {
    assert_eq!(LaunchMode::default(), LaunchMode::Standard);
    assert_eq!(LaunchMode::from_manifest_name("standard"), Some(LaunchMode::Standard));
    assert_eq!(LaunchMode::from_manifest_name("singleTop"), Some(LaunchMode::SingleTop));
    assert_eq!(LaunchMode::from_manifest_name("singleTask"), Some(LaunchMode::SingleTask));
    assert_eq!(
        LaunchMode::from_manifest_name("singleInstance"),
        Some(LaunchMode::SingleInstance)
    );
    assert_eq!(LaunchMode::from_manifest_name("bogus"), None);
    for mode in [
        LaunchMode::Standard,
        LaunchMode::SingleTop,
        LaunchMode::SingleTask,
        LaunchMode::SingleInstance,
    ] {
        assert_eq!(LaunchMode::from_manifest_name(mode.manifest_name()), Some(mode));
    }

    let component = ComponentName::new("com.example.app", "com.example.app.MainActivity");
    assert_eq!(component.full_name(), "com.example.app/com.example.app.MainActivity");
    assert_eq!(component.to_string(), "com.example.app/com.example.app.MainActivity");

    let info = ActivityInfo::new(component.clone());
    assert_eq!(info.affinity(), "com.example.app");
    let info = info.with_task_affinity("com.example.other");
    assert_eq!(info.affinity(), "com.example.other");

    let intent = Intent::new()
        .set_action("android.intent.action.VIEW")
        .add_flags(FLAG_ACTIVITY_CLEAR_TOP)
        .add_flags(FLAG_ACTIVITY_NEW_TASK);
    assert!(intent.has_flag(FLAG_ACTIVITY_CLEAR_TOP));
    assert!(intent.has_flag(FLAG_ACTIVITY_NEW_TASK));
    assert!(!intent.has_flag(FLAG_ACTIVITY_SINGLE_TOP));
    assert_eq!(intent.component(), None);
}

#[test]
fn invalid_operations_return_errors() {
    let mut stack = ActivityStack::new();
    assert_eq!(stack.launch(Intent::new()), Err(StackError::MissingComponent));
    assert_eq!(
        stack.start_activity(99, intent(&main_activity())),
        Err(StackError::UnknownActivity(99))
    );
    assert_eq!(stack.finish_activity(42), Err(StackError::UnknownActivity(42)));
    assert_eq!(
        stack.set_result(42, RESULT_OK, None),
        Err(StackError::UnknownActivity(42))
    );
    assert_eq!(stack.recreate(42), Err(StackError::UnknownActivity(42)));
    assert_eq!(
        stack.save_instance_state(42, SavedState::new()),
        Err(StackError::UnknownActivity(42))
    );

    let main_id = stack.launch(intent(&main_activity())).unwrap();
    assert_eq!(
        stack.start_activity_for_result(main_id, intent(&detail_activity()), -1),
        Err(StackError::InvalidRequestCode(-1))
    );
    stack.finish_activity(main_id).unwrap();
    // A finished instance id is gone for every operation.
    assert_eq!(stack.back(), Ok(None));
    assert_eq!(stack.finish_activity(main_id), Err(StackError::UnknownActivity(main_id)));
    assert_eq!(
        stack.start_activity(main_id, intent(&detail_activity())),
        Err(StackError::UnknownActivity(main_id))
    );
    assert!(stack.events().iter().all(|r| r.name() != "onActivityResult"));
}
