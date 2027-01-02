// SPDX-License-Identifier: GPL-3.0-or-later
//! Clean-room accessibility node tree bridge.
//!
//! Models the part of Android's accessibility framework that turns a view
//! hierarchy into the node snapshots an accessibility service consumes:
//!
//! * [`AccessibilityViewTree`] — generic view-tree trait a host (e.g. the
//!   runtime's view hierarchy) implements. The tree is addressed through an
//!   opaque `Node` handle; the trait exposes text, content description, class
//!   name, view id resource name, bounds, state flags and action dispatch.
//! * [`AccessibilityNodeInfo`] — one snapshot node with a stable `node_id`,
//!   a parent link (`parent_id`) and ordered child links (`child_ids`).
//! * [`AccessibilityTreeBuilder`] / [`AccessibilityNodeTree`] — walks the view
//!   tree from its root and builds a flat, pre-order node list. Node ids are
//!   allocated per builder and stay stable across rebuilds for the same view,
//!   so a service can keep referring to a node while the tree refreshes.
//!   Searches mirror `findAccessibilityNodeInfosByText` (case-insensitive
//!   substring over text and content description) and
//!   `findAccessibilityNodeInfosByViewId` (exact view id match).
//! * [`AccessibilityBridge`] — owns a view tree plus the accessibility enabled
//!   state. It builds snapshots, dispatches [`AccessibilityAction`]s to the
//!   view tree, refreshes the snapshot after a successful action and queues
//!   [`AccessibilityEvent`]s (window content changed, view clicked, view long
//!   clicked, view scrolled, view text changed, view focused). Nothing is
//!   dispatched and no event is emitted while accessibility is disabled.
//!
//! The module is `std`-only and independent of the VM/JNI layer so the bridge
//! can be unit-tested with a fake view tree.

use std::collections::{HashMap, HashSet};
use std::hash::Hash;

// ---------------------------------------------------------------------------
// Android accessibility constants
// ---------------------------------------------------------------------------

/// `AccessibilityEvent.TYPE_VIEW_CLICKED`.
pub const TYPE_VIEW_CLICKED: i32 = 0x0000_0001;
/// `AccessibilityEvent.TYPE_VIEW_LONG_CLICKED`.
pub const TYPE_VIEW_LONG_CLICKED: i32 = 0x0000_0002;
/// `AccessibilityEvent.TYPE_VIEW_FOCUSED`.
pub const TYPE_VIEW_FOCUSED: i32 = 0x0000_0008;
/// `AccessibilityEvent.TYPE_VIEW_TEXT_CHANGED`.
pub const TYPE_VIEW_TEXT_CHANGED: i32 = 0x0000_0010;
/// `AccessibilityEvent.TYPE_WINDOW_CONTENT_CHANGED`.
pub const TYPE_WINDOW_CONTENT_CHANGED: i32 = 0x0000_0800;
/// `AccessibilityEvent.TYPE_VIEW_SCROLLED`.
pub const TYPE_VIEW_SCROLLED: i32 = 0x0000_1000;

/// `AccessibilityNodeInfo.ACTION_FOCUS`.
pub const ACTION_FOCUS: i32 = 0x0000_0001;
/// `AccessibilityNodeInfo.ACTION_CLICK`.
pub const ACTION_CLICK: i32 = 0x0000_0010;
/// `AccessibilityNodeInfo.ACTION_LONG_CLICK`.
pub const ACTION_LONG_CLICK: i32 = 0x0000_0020;
/// `AccessibilityNodeInfo.ACTION_SCROLL_FORWARD`.
pub const ACTION_SCROLL_FORWARD: i32 = 0x0000_1000;
/// `AccessibilityNodeInfo.ACTION_SCROLL_BACKWARD`.
pub const ACTION_SCROLL_BACKWARD: i32 = 0x0000_2000;
/// `AccessibilityNodeInfo.ACTION_SET_TEXT`.
pub const ACTION_SET_TEXT: i32 = 0x0020_0000;

// ---------------------------------------------------------------------------
// Geometry
// ---------------------------------------------------------------------------

/// Screen-space rectangle (`AccessibilityNodeInfo.getBoundsInScreen`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const ZERO: Rect = Rect {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };

    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub const fn width(&self) -> i32 {
        self.right - self.left
    }

    pub const fn height(&self) -> i32 {
        self.bottom - self.top
    }

    pub fn is_empty(&self) -> bool {
        self.width() <= 0 || self.height() <= 0
    }

    /// Half-open hit test, matching `Rect.contains`.
    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }

    pub const fn center(&self) -> (i32, i32) {
        ((self.left + self.right) / 2, (self.top + self.bottom) / 2)
    }
}

// ---------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------

/// An accessibility action requested against a node.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AccessibilityAction {
    Click,
    LongClick,
    ScrollForward,
    ScrollBackward,
    SetText(String),
    Focus,
}

impl AccessibilityAction {
    /// The Android `ACTION_*` id this action corresponds to.
    pub fn action_id(&self) -> i32 {
        match self {
            Self::Click => ACTION_CLICK,
            Self::LongClick => ACTION_LONG_CLICK,
            Self::ScrollForward => ACTION_SCROLL_FORWARD,
            Self::ScrollBackward => ACTION_SCROLL_BACKWARD,
            Self::SetText(_) => ACTION_SET_TEXT,
            Self::Focus => ACTION_FOCUS,
        }
    }

    /// Rebuild an action from an Android `ACTION_*` id. `text` carries the
    /// argument of `ACTION_SET_TEXT`.
    pub fn from_action_id(action_id: i32, text: Option<String>) -> Option<Self> {
        match action_id {
            ACTION_CLICK => Some(Self::Click),
            ACTION_LONG_CLICK => Some(Self::LongClick),
            ACTION_SCROLL_FORWARD => Some(Self::ScrollForward),
            ACTION_SCROLL_BACKWARD => Some(Self::ScrollBackward),
            ACTION_SET_TEXT => Some(Self::SetText(text.unwrap_or_default())),
            ACTION_FOCUS => Some(Self::Focus),
            _ => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Generic view-tree trait
// ---------------------------------------------------------------------------

/// A view hierarchy that can be exposed to accessibility.
///
/// `Node` is an opaque handle chosen by the host. The runtime implementation
/// typically wraps a view index or a node id from an activity's view root.
pub trait AccessibilityViewTree {
    type Node: Copy + Eq + Hash;

    /// The root view of the window, if any.
    fn root(&self) -> Option<Self::Node>;
    fn parent(&self, node: Self::Node) -> Option<Self::Node>;
    fn children(&self, node: Self::Node) -> Vec<Self::Node>;

    fn text(&self, _node: Self::Node) -> Option<String> {
        None
    }
    fn content_description(&self, _node: Self::Node) -> Option<String> {
        None
    }
    fn class_name(&self, _node: Self::Node) -> Option<String> {
        None
    }
    fn view_id_resource_name(&self, _node: Self::Node) -> Option<String> {
        None
    }
    fn bounds_in_screen(&self, _node: Self::Node) -> Rect {
        Rect::ZERO
    }

    fn is_clickable(&self, _node: Self::Node) -> bool {
        false
    }
    fn is_long_clickable(&self, _node: Self::Node) -> bool {
        false
    }
    fn is_scrollable(&self, _node: Self::Node) -> bool {
        false
    }
    fn is_enabled(&self, _node: Self::Node) -> bool {
        true
    }
    fn is_focused(&self, _node: Self::Node) -> bool {
        false
    }
    fn is_selected(&self, _node: Self::Node) -> bool {
        false
    }
    fn is_checkable(&self, _node: Self::Node) -> bool {
        false
    }
    fn is_checked(&self, _node: Self::Node) -> bool {
        false
    }
    fn is_visible_to_user(&self, _node: Self::Node) -> bool {
        true
    }

    /// Apply `action` to `node`. Return `true` when the view accepted and
    /// handled the action (typically mutating its own state first).
    fn perform_action(&mut self, _node: Self::Node, _action: &AccessibilityAction) -> bool {
        false
    }
}

// ---------------------------------------------------------------------------
// Node info
// ---------------------------------------------------------------------------

/// Snapshot of one view, mirroring `android.view.accessibility.AccessibilityNodeInfo`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessibilityNodeInfo {
    /// Stable id assigned by the builder for the source view.
    pub node_id: i64,
    pub window_id: i32,
    pub parent_id: Option<i64>,
    /// Ordered child ids (`getChildCount` / `getChild(i)`).
    pub child_ids: Vec<i64>,
    pub text: Option<String>,
    pub content_description: Option<String>,
    pub class_name: Option<String>,
    pub view_id_resource_name: Option<String>,
    pub package_name: String,
    pub bounds_in_screen: Rect,
    pub clickable: bool,
    pub long_clickable: bool,
    pub scrollable: bool,
    pub enabled: bool,
    pub focused: bool,
    pub selected: bool,
    pub checkable: bool,
    pub checked: bool,
    pub visible_to_user: bool,
}

impl AccessibilityNodeInfo {
    pub fn child_count(&self) -> usize {
        self.child_ids.len()
    }

    /// Direct child by position, if present.
    pub fn child(&self, index: usize) -> Option<i64> {
        self.child_ids.get(index).copied()
    }
}

// ---------------------------------------------------------------------------
// Tree builder + snapshot
// ---------------------------------------------------------------------------

/// Builds [`AccessibilityNodeInfo`] snapshots from an [`AccessibilityViewTree`].
///
/// The builder owns the source-handle to node-id mapping, so ids remain stable
/// across repeated [`build`](Self::build) calls for the same builder. Create
/// one builder per window.
pub struct AccessibilityTreeBuilder<T: AccessibilityViewTree> {
    window_id: i32,
    package_name: String,
    ids: HashMap<T::Node, i64>,
    sources: HashMap<i64, T::Node>,
    next_id: i64,
}

impl<T: AccessibilityViewTree> Default for AccessibilityTreeBuilder<T> {
    fn default() -> Self {
        Self::new()
    }
}

impl<T: AccessibilityViewTree> AccessibilityTreeBuilder<T> {
    pub fn new() -> Self {
        Self {
            window_id: 0,
            package_name: String::new(),
            ids: HashMap::new(),
            sources: HashMap::new(),
            next_id: 1,
        }
    }

    pub fn with_window(mut self, window_id: i32, package_name: impl Into<String>) -> Self {
        self.set_window(window_id, package_name);
        self
    }

    pub fn set_window(&mut self, window_id: i32, package_name: impl Into<String>) {
        self.window_id = window_id;
        self.package_name = package_name.into();
    }

    pub fn window_id(&self) -> i32 {
        self.window_id
    }

    pub fn package_name(&self) -> &str {
        &self.package_name
    }

    /// Forget every allocated id (the next build starts from scratch).
    pub fn clear(&mut self) {
        self.ids.clear();
        self.sources.clear();
        self.next_id = 1;
    }

    /// Node id already allocated for a source view handle.
    pub fn node_id_of(&self, node: T::Node) -> Option<i64> {
        self.ids.get(&node).copied()
    }

    /// Source view handle behind a previously allocated node id.
    pub fn source_node(&self, node_id: i64) -> Option<T::Node> {
        self.sources.get(&node_id).copied()
    }

    /// Walk the view tree from its root and return a fresh node snapshot.
    ///
    /// Traversal is pre-order (root first, children in `children` order) and
    /// cycle-safe: a view reachable through several paths is visited once.
    pub fn build(&mut self, tree: &T) -> AccessibilityNodeTree {
        let mut nodes = Vec::new();
        let mut visited = HashSet::new();
        let root_id = tree
            .root()
            .and_then(|root| self.visit(tree, root, None, &mut nodes, &mut visited));
        AccessibilityNodeTree {
            window_id: self.window_id,
            package_name: self.package_name.clone(),
            root_id,
            nodes,
        }
    }

    fn visit(
        &mut self,
        tree: &T,
        node: T::Node,
        parent_id: Option<i64>,
        nodes: &mut Vec<AccessibilityNodeInfo>,
        visited: &mut HashSet<T::Node>,
    ) -> Option<i64> {
        if !visited.insert(node) {
            return None;
        }
        let id = match self.ids.get(&node) {
            Some(id) => *id,
            None => {
                let id = self.next_id;
                self.next_id += 1;
                self.ids.insert(node, id);
                self.sources.insert(id, node);
                id
            }
        };
        let index = nodes.len();
        nodes.push(AccessibilityNodeInfo {
            node_id: id,
            window_id: self.window_id,
            parent_id,
            child_ids: Vec::new(),
            text: tree.text(node),
            content_description: tree.content_description(node),
            class_name: tree.class_name(node),
            view_id_resource_name: tree.view_id_resource_name(node),
            package_name: self.package_name.clone(),
            bounds_in_screen: tree.bounds_in_screen(node),
            clickable: tree.is_clickable(node),
            long_clickable: tree.is_long_clickable(node),
            scrollable: tree.is_scrollable(node),
            enabled: tree.is_enabled(node),
            focused: tree.is_focused(node),
            selected: tree.is_selected(node),
            checkable: tree.is_checkable(node),
            checked: tree.is_checked(node),
            visible_to_user: tree.is_visible_to_user(node),
        });
        let mut child_ids = Vec::new();
        for child in tree.children(node) {
            if let Some(child_id) = self.visit(tree, child, Some(id), nodes, visited) {
                child_ids.push(child_id);
            }
        }
        nodes[index].child_ids = child_ids;
        Some(id)
    }
}

/// An immutable snapshot of the accessibility node tree of one window.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AccessibilityNodeTree {
    pub window_id: i32,
    pub package_name: String,
    pub root_id: Option<i64>,
    pub nodes: Vec<AccessibilityNodeInfo>,
}

impl AccessibilityNodeTree {
    /// One-shot build using a fresh id allocator.
    pub fn build<T: AccessibilityViewTree>(
        tree: &T,
        window_id: i32,
        package_name: impl Into<String>,
    ) -> Self {
        AccessibilityTreeBuilder::<T>::new()
            .with_window(window_id, package_name)
            .build(tree)
    }

    pub fn node(&self, node_id: i64) -> Option<&AccessibilityNodeInfo> {
        self.nodes.iter().find(|n| n.node_id == node_id)
    }

    pub fn root(&self) -> Option<&AccessibilityNodeInfo> {
        self.root_id.and_then(|id| self.node(id))
    }

    pub fn parent_of(&self, node_id: i64) -> Option<&AccessibilityNodeInfo> {
        self.node(node_id)
            .and_then(|n| n.parent_id)
            .and_then(|id| self.node(id))
    }

    pub fn children_of(&self, node_id: i64) -> Vec<&AccessibilityNodeInfo> {
        match self.node(node_id) {
            Some(node) => node
                .child_ids
                .iter()
                .filter_map(|id| self.node(*id))
                .collect(),
            None => Vec::new(),
        }
    }

    /// Nodes in the subtree rooted at `root_id`, in pre-order document order.
    fn subtree_preorder(&self, root_id: i64) -> Vec<&AccessibilityNodeInfo> {
        let mut out = Vec::new();
        let mut stack = vec![root_id];
        let mut seen = HashSet::new();
        while let Some(id) = stack.pop() {
            if !seen.insert(id) {
                continue;
            }
            if let Some(node) = self.node(id) {
                out.push(node);
                for child_id in node.child_ids.iter().rev() {
                    stack.push(*child_id);
                }
            }
        }
        out
    }

    /// `AccessibilityNodeInfo.findAccessibilityNodeInfosByText`: case-insensitive
    /// containment over `text` and `content_description`, searched from the
    /// window root. An empty query matches nothing.
    pub fn find_accessibility_node_infos_by_text(
        &self,
        text: &str,
    ) -> Vec<&AccessibilityNodeInfo> {
        match self.root_id {
            Some(root_id) => self.find_accessibility_node_infos_by_text_from(root_id, text),
            None => Vec::new(),
        }
    }

    /// Same search confined to the subtree rooted at `root_id`.
    pub fn find_accessibility_node_infos_by_text_from(
        &self,
        root_id: i64,
        text: &str,
    ) -> Vec<&AccessibilityNodeInfo> {
        let needle = text.to_lowercase();
        if needle.is_empty() {
            return Vec::new();
        }
        self.subtree_preorder(root_id)
            .into_iter()
            .filter(|node| {
                [node.text.as_deref(), node.content_description.as_deref()]
                    .into_iter()
                    .flatten()
                    .any(|value| value.to_lowercase().contains(&needle))
            })
            .collect()
    }

    /// Short alias for [`find_accessibility_node_infos_by_text`](Self::find_accessibility_node_infos_by_text).
    pub fn find_by_text(&self, text: &str) -> Vec<&AccessibilityNodeInfo> {
        self.find_accessibility_node_infos_by_text(text)
    }

    /// `AccessibilityNodeInfo.findAccessibilityNodeInfosByViewId`: exact match
    /// on `view_id_resource_name`, searched from the window root.
    pub fn find_accessibility_node_infos_by_view_id(
        &self,
        view_id: &str,
    ) -> Vec<&AccessibilityNodeInfo> {
        match self.root_id {
            Some(root_id) => self.find_accessibility_node_infos_by_view_id_from(root_id, view_id),
            None => Vec::new(),
        }
    }

    /// Same search confined to the subtree rooted at `root_id`.
    pub fn find_accessibility_node_infos_by_view_id_from(
        &self,
        root_id: i64,
        view_id: &str,
    ) -> Vec<&AccessibilityNodeInfo> {
        if view_id.is_empty() {
            return Vec::new();
        }
        self.subtree_preorder(root_id)
            .into_iter()
            .filter(|node| node.view_id_resource_name.as_deref() == Some(view_id))
            .collect()
    }

    /// Short alias for [`find_accessibility_node_infos_by_view_id`](Self::find_accessibility_node_infos_by_view_id).
    pub fn find_by_view_id(&self, view_id: &str) -> Vec<&AccessibilityNodeInfo> {
        self.find_accessibility_node_infos_by_view_id(view_id)
    }
}

// ---------------------------------------------------------------------------
// Events
// ---------------------------------------------------------------------------

/// An accessibility event queued for the service layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccessibilityEvent {
    /// One of the `TYPE_*` constants.
    pub event_type: i32,
    /// Monotonic event clock (starts at 1 for the first event of a bridge).
    pub event_time: i64,
    pub window_id: i32,
    pub package_name: String,
    pub source_node_id: Option<i64>,
    pub class_name: Option<String>,
    pub text: Option<String>,
    pub content_description: Option<String>,
    pub view_id_resource_name: Option<String>,
}

fn action_event_type(action: &AccessibilityAction) -> i32 {
    match action {
        AccessibilityAction::Click => TYPE_VIEW_CLICKED,
        AccessibilityAction::LongClick => TYPE_VIEW_LONG_CLICKED,
        AccessibilityAction::ScrollForward | AccessibilityAction::ScrollBackward => {
            TYPE_VIEW_SCROLLED
        }
        AccessibilityAction::SetText(_) => TYPE_VIEW_TEXT_CHANGED,
        AccessibilityAction::Focus => TYPE_VIEW_FOCUSED,
    }
}

// ---------------------------------------------------------------------------
// Bridge
// ---------------------------------------------------------------------------

/// Ties a view tree, the accessibility enabled state, snapshot building,
/// action dispatch and event generation together.
///
/// A snapshot is taken by [`build_tree`](Self::build_tree). Actions and events
/// refer to node ids from the most recent snapshot. Starting enabled mirrors a
/// device with an accessibility service active; call
/// [`set_enabled(false)`](Self::set_enabled) to model accessibility being off.
pub struct AccessibilityBridge<T: AccessibilityViewTree> {
    tree: T,
    builder: AccessibilityTreeBuilder<T>,
    snapshot: Option<AccessibilityNodeTree>,
    enabled: bool,
    events: Vec<AccessibilityEvent>,
    next_event_time: i64,
}

impl<T: AccessibilityViewTree> AccessibilityBridge<T> {
    pub fn new(tree: T, window_id: i32, package_name: impl Into<String>) -> Self {
        Self {
            tree,
            builder: AccessibilityTreeBuilder::new().with_window(window_id, package_name),
            snapshot: None,
            enabled: true,
            events: Vec::new(),
            next_event_time: 1,
        }
    }

    pub fn view_tree(&self) -> &T {
        &self.tree
    }

    pub fn view_tree_mut(&mut self) -> &mut T {
        &mut self.tree
    }

    pub fn window_id(&self) -> i32 {
        self.builder.window_id()
    }

    pub fn package_name(&self) -> &str {
        self.builder.package_name()
    }

    /// Accessibility enabled state (Android `AccessibilityManager.isEnabled`).
    pub fn is_enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    /// Rebuild the node snapshot and return it. Node ids stay stable for views
    /// that were already present in an earlier build.
    pub fn build_tree(&mut self) -> &AccessibilityNodeTree {
        let snapshot = self.builder.build(&self.tree);
        self.snapshot = Some(snapshot);
        self.snapshot.as_ref().unwrap()
    }

    /// The most recent snapshot, if [`build_tree`](Self::build_tree) was called.
    pub fn snapshot(&self) -> Option<&AccessibilityNodeTree> {
        self.snapshot.as_ref()
    }

    /// Node id allocated to a source view handle in the current builder.
    pub fn node_id_for(&self, source: T::Node) -> Option<i64> {
        self.builder.node_id_of(source)
    }

    fn in_snapshot(&self, node_id: i64) -> bool {
        self.snapshot
            .as_ref()
            .map_or(false, |tree| tree.node(node_id).is_some())
    }

    /// Dispatch an action to the view behind `node_id` (which must be part of
    /// the current snapshot). On success the snapshot is rebuilt so later
    /// reads see the new state, and the matching event is queued. Returns
    /// `false` when accessibility is disabled, the node is unknown, or the
    /// view rejected the action — in those cases nothing is queued.
    pub fn perform_action(&mut self, node_id: i64, action: AccessibilityAction) -> bool {
        if !self.enabled || !self.in_snapshot(node_id) {
            return false;
        }
        let Some(source) = self.builder.source_node(node_id) else {
            return false;
        };
        if !self.tree.perform_action(source, &action) {
            return false;
        }
        self.build_tree();
        let event_type = action_event_type(&action);
        self.push_event(event_type, node_id);
        true
    }

    /// Emit `TYPE_WINDOW_CONTENT_CHANGED` for the subtree rooted at `node_id`.
    pub fn notify_content_changed(&mut self, node_id: i64) -> bool {
        self.send_event(TYPE_WINDOW_CONTENT_CHANGED, node_id)
    }

    /// Queue an event of `event_type` sourced at `node_id`. Returns `false`
    /// when accessibility is disabled or the node is not in the snapshot.
    pub fn send_event(&mut self, event_type: i32, node_id: i64) -> bool {
        if !self.enabled || !self.in_snapshot(node_id) {
            return false;
        }
        self.push_event(event_type, node_id)
    }

    fn push_event(&mut self, event_type: i32, node_id: i64) -> bool {
        let Some(info) = self.snapshot.as_ref().and_then(|tree| tree.node(node_id)) else {
            return false;
        };
        let event = AccessibilityEvent {
            event_type,
            event_time: self.next_event_time,
            window_id: self.builder.window_id(),
            package_name: self.builder.package_name().to_string(),
            source_node_id: Some(node_id),
            class_name: info.class_name.clone(),
            text: info.text.clone(),
            content_description: info.content_description.clone(),
            view_id_resource_name: info.view_id_resource_name.clone(),
        };
        self.next_event_time += 1;
        self.events.push(event);
        true
    }

    /// Queued events, oldest first.
    pub fn events(&self) -> &[AccessibilityEvent] {
        &self.events
    }

    /// Remove and return every queued event, oldest first.
    pub fn drain_events(&mut self) -> Vec<AccessibilityEvent> {
        std::mem::take(&mut self.events)
    }

    /// Remove and return the oldest queued event.
    pub fn pop_event(&mut self) -> Option<AccessibilityEvent> {
        if self.events.is_empty() {
            None
        } else {
            Some(self.events.remove(0))
        }
    }
}
