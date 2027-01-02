// SPDX-License-Identifier: GPL-3.0-or-later
//! Integration tests for the clean-room accessibility node tree bridge
//! (`minidex_runtime::accessibility`).

use minidex_runtime::accessibility::*;

// ---------------------------------------------------------------------------
// Fake view tree
// ---------------------------------------------------------------------------

#[derive(Clone)]
struct FakeView {
    parent: Option<usize>,
    children: Vec<usize>,
    text: Option<String>,
    content_description: Option<String>,
    class_name: String,
    view_id: Option<String>,
    bounds: Rect,
    clickable: bool,
    long_clickable: bool,
    scrollable: bool,
    enabled: bool,
    focused: bool,
    selected: bool,
    checkable: bool,
    checked: bool,
    visible_to_user: bool,
    click_count: u32,
    long_click_count: u32,
    scroll_y: i32,
}

impl FakeView {
    fn new(class_name: &str) -> Self {
        Self {
            parent: None,
            children: Vec::new(),
            text: None,
            content_description: None,
            class_name: class_name.to_string(),
            view_id: None,
            bounds: Rect::ZERO,
            clickable: false,
            long_clickable: false,
            scrollable: false,
            enabled: true,
            focused: false,
            selected: false,
            checkable: false,
            checked: false,
            visible_to_user: true,
            click_count: 0,
            long_click_count: 0,
            scroll_y: 0,
        }
    }

    fn text(mut self, text: &str) -> Self {
        self.text = Some(text.to_string());
        self
    }

    fn content_desc(mut self, desc: &str) -> Self {
        self.content_description = Some(desc.to_string());
        self
    }

    fn view_id(mut self, id: &str) -> Self {
        self.view_id = Some(id.to_string());
        self
    }

    fn bounds(mut self, left: i32, top: i32, right: i32, bottom: i32) -> Self {
        self.bounds = Rect::new(left, top, right, bottom);
        self
    }

    fn clickable(mut self) -> Self {
        self.clickable = true;
        self
    }

    fn long_clickable(mut self) -> Self {
        self.long_clickable = true;
        self
    }

    fn scrollable(mut self) -> Self {
        self.scrollable = true;
        self
    }

    fn focused(mut self) -> Self {
        self.focused = true;
        self
    }

    fn selected(mut self) -> Self {
        self.selected = true;
        self
    }

    fn checkable(mut self, checked: bool) -> Self {
        self.checkable = true;
        self.checked = checked;
        self
    }

    fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }

    fn hidden(mut self) -> Self {
        self.visible_to_user = false;
        self
    }
}

struct FakeTree {
    views: Vec<FakeView>,
    root: Option<usize>,
}

impl FakeTree {
    fn new() -> Self {
        Self {
            views: Vec::new(),
            root: None,
        }
    }

    fn add(&mut self, parent: Option<usize>, view: FakeView) -> usize {
        let index = self.views.len();
        self.views.push(view);
        self.views[index].parent = parent;
        if let Some(p) = parent {
            self.views[p].children.push(index);
        } else if self.root.is_none() {
            self.root = Some(index);
        }
        index
    }

    fn detach(&mut self, node: usize) {
        let parent = self.views[node].parent;
        if let Some(p) = parent {
            self.views[p].children.retain(|&c| c != node);
        }
    }

    fn view(&self, node: usize) -> &FakeView {
        &self.views[node]
    }

    fn view_mut(&mut self, node: usize) -> &mut FakeView {
        &mut self.views[node]
    }
}

impl AccessibilityViewTree for FakeTree {
    type Node = usize;

    fn root(&self) -> Option<usize> {
        self.root
    }

    fn parent(&self, node: usize) -> Option<usize> {
        self.views[node].parent
    }

    fn children(&self, node: usize) -> Vec<usize> {
        self.views[node].children.clone()
    }

    fn text(&self, node: usize) -> Option<String> {
        self.views[node].text.clone()
    }

    fn content_description(&self, node: usize) -> Option<String> {
        self.views[node].content_description.clone()
    }

    fn class_name(&self, node: usize) -> Option<String> {
        Some(self.views[node].class_name.clone())
    }

    fn view_id_resource_name(&self, node: usize) -> Option<String> {
        self.views[node].view_id.clone()
    }

    fn bounds_in_screen(&self, node: usize) -> Rect {
        self.views[node].bounds
    }

    fn is_clickable(&self, node: usize) -> bool {
        self.views[node].clickable
    }

    fn is_long_clickable(&self, node: usize) -> bool {
        self.views[node].long_clickable
    }

    fn is_scrollable(&self, node: usize) -> bool {
        self.views[node].scrollable
    }

    fn is_enabled(&self, node: usize) -> bool {
        self.views[node].enabled
    }

    fn is_focused(&self, node: usize) -> bool {
        self.views[node].focused
    }

    fn is_selected(&self, node: usize) -> bool {
        self.views[node].selected
    }

    fn is_checkable(&self, node: usize) -> bool {
        self.views[node].checkable
    }

    fn is_checked(&self, node: usize) -> bool {
        self.views[node].checked
    }

    fn is_visible_to_user(&self, node: usize) -> bool {
        self.views[node].visible_to_user
    }

    fn perform_action(&mut self, node: usize, action: &AccessibilityAction) -> bool {
        if !self.views[node].enabled {
            return false;
        }
        match action {
            AccessibilityAction::Click => {
                if !self.views[node].clickable {
                    return false;
                }
                self.views[node].click_count += 1;
                true
            }
            AccessibilityAction::LongClick => {
                if !self.views[node].long_clickable {
                    return false;
                }
                self.views[node].long_click_count += 1;
                true
            }
            AccessibilityAction::ScrollForward => {
                if !self.views[node].scrollable {
                    return false;
                }
                self.views[node].scroll_y += 100;
                true
            }
            AccessibilityAction::ScrollBackward => {
                if !self.views[node].scrollable {
                    return false;
                }
                self.views[node].scroll_y -= 100;
                true
            }
            AccessibilityAction::SetText(text) => {
                if self.views[node].class_name != "android.widget.EditText" {
                    return false;
                }
                self.views[node].text = Some(text.clone());
                true
            }
            AccessibilityAction::Focus => {
                for view in self.views.iter_mut() {
                    view.focused = false;
                }
                self.views[node].focused = true;
                true
            }
        }
    }
}

const PKG: &str = "com.example.settings";
const ROOT_ID: &str = "com.example.settings:id/root";
const ROW_ID: &str = "com.example.settings:id/row";

struct Handles {
    root: usize,
    header: usize,
    list: usize,
    row_wifi: usize,
    row_bt: usize,
    input: usize,
    apply: usize,
}

fn sample() -> (FakeTree, Handles) {
    let mut tree = FakeTree::new();
    let root = tree.add(
        None,
        FakeView::new("android.widget.FrameLayout")
            .view_id(ROOT_ID)
            .bounds(0, 0, 1080, 1920),
    );
    let header = tree.add(
        Some(root),
        FakeView::new("android.widget.TextView")
            .text("Settings")
            .content_desc("Settings header")
            .view_id("com.example.settings:id/title")
            .bounds(0, 0, 1080, 200),
    );
    let list = tree.add(
        Some(root),
        FakeView::new("android.widget.ScrollView")
            .scrollable()
            .view_id("com.example.settings:id/list")
            .bounds(0, 200, 1080, 1600),
    );
    let row_wifi = tree.add(
        Some(list),
        FakeView::new("android.widget.CheckBox")
            .text("Wi-Fi")
            .content_desc("Wi-Fi toggle")
            .view_id(ROW_ID)
            .bounds(0, 200, 1080, 320)
            .clickable()
            .long_clickable()
            .selected()
            .checkable(true),
    );
    let row_bt = tree.add(
        Some(list),
        FakeView::new("android.widget.CheckBox")
            .text("Bluetooth")
            .content_desc("Bluetooth toggle")
            .view_id(ROW_ID)
            .bounds(0, 320, 1080, 440)
            .clickable()
            .checkable(false)
            .disabled(),
    );
    let input = tree.add(
        Some(root),
        FakeView::new("android.widget.EditText")
            .text("Hello")
            .view_id("com.example.settings:id/input")
            .bounds(0, 1600, 1080, 1700)
            .clickable()
            .focused(),
    );
    let apply = tree.add(
        Some(root),
        FakeView::new("android.widget.Button")
            .text("Apply")
            .content_desc("Apply changes")
            .view_id("com.example.settings:id/button")
            .bounds(0, 1700, 1080, 1800)
            .clickable()
            .hidden(),
    );
    (
        tree,
        Handles {
            root,
            header,
            list,
            row_wifi,
            row_bt,
            input,
            apply,
        },
    )
}

fn bridge_and_ids() -> (AccessibilityBridge<FakeTree>, Handles, Vec<i64>) {
    let (tree, h) = sample();
    let mut bridge = AccessibilityBridge::new(tree, 7, PKG);
    let _ = bridge.build_tree();
    let ids = [h.root, h.header, h.list, h.row_wifi, h.row_bt, h.input, h.apply]
        .iter()
        .map(|handle| bridge.node_id_for(*handle).expect("node id allocated after build"))
        .collect();
    (bridge, h, ids)
}

// ---------------------------------------------------------------------------
// Rect / action ids
// ---------------------------------------------------------------------------

#[test]
fn rect_geometry_helpers() {
    let r = Rect::new(10, 20, 110, 220);
    assert_eq!(r.width(), 100);
    assert_eq!(r.height(), 200);
    assert!(!r.is_empty());
    assert_eq!(r.center(), (60, 120));
    assert!(r.contains(10, 20));
    assert!(r.contains(109, 219));
    assert!(!r.contains(110, 20));
    assert!(!r.contains(10, 220));
    assert!(Rect::ZERO.is_empty());
    assert!(!Rect::ZERO.contains(0, 0));
    assert_eq!(Rect::default(), Rect::ZERO);
}

#[test]
fn action_ids_round_trip() {
    assert_eq!(AccessibilityAction::Click.action_id(), ACTION_CLICK);
    assert_eq!(AccessibilityAction::LongClick.action_id(), ACTION_LONG_CLICK);
    assert_eq!(
        AccessibilityAction::ScrollForward.action_id(),
        ACTION_SCROLL_FORWARD
    );
    assert_eq!(
        AccessibilityAction::ScrollBackward.action_id(),
        ACTION_SCROLL_BACKWARD
    );
    assert_eq!(
        AccessibilityAction::SetText("x".into()).action_id(),
        ACTION_SET_TEXT
    );
    assert_eq!(AccessibilityAction::Focus.action_id(), ACTION_FOCUS);

    assert_eq!(
        AccessibilityAction::from_action_id(ACTION_CLICK, None),
        Some(AccessibilityAction::Click)
    );
    assert_eq!(
        AccessibilityAction::from_action_id(ACTION_LONG_CLICK, None),
        Some(AccessibilityAction::LongClick)
    );
    assert_eq!(
        AccessibilityAction::from_action_id(ACTION_SCROLL_FORWARD, None),
        Some(AccessibilityAction::ScrollForward)
    );
    assert_eq!(
        AccessibilityAction::from_action_id(ACTION_SCROLL_BACKWARD, None),
        Some(AccessibilityAction::ScrollBackward)
    );
    assert_eq!(
        AccessibilityAction::from_action_id(ACTION_SET_TEXT, Some("abc".into())),
        Some(AccessibilityAction::SetText("abc".into()))
    );
    assert_eq!(
        AccessibilityAction::from_action_id(ACTION_SET_TEXT, None),
        Some(AccessibilityAction::SetText(String::new()))
    );
    assert_eq!(
        AccessibilityAction::from_action_id(ACTION_FOCUS, None),
        Some(AccessibilityAction::Focus)
    );
    assert_eq!(AccessibilityAction::from_action_id(0x0bad_f00d, None), None);
}

// ---------------------------------------------------------------------------
// Tree building / links
// ---------------------------------------------------------------------------

#[test]
fn builds_preorder_tree_with_all_node_fields() {
    let (tree, h) = sample();
    let snap = AccessibilityNodeTree::build(&tree, 3, PKG);

    assert_eq!(snap.window_id, 3);
    assert_eq!(snap.package_name, PKG);
    assert_eq!(snap.nodes.len(), 7);
    let root = snap.root().expect("root present");
    assert_eq!(root.node_id, snap.root_id.unwrap());
    assert_eq!(root.parent_id, None);
    assert_eq!(root.class_name.as_deref(), Some("android.widget.FrameLayout"));
    assert_eq!(root.bounds_in_screen, Rect::new(0, 0, 1080, 1920));
    assert_eq!(root.child_count(), 4);

    // Children stay in the order the view tree reports them.
    let child_ids = &root.child_ids;
    assert_eq!(snap.node(child_ids[0]).unwrap().node_id, child_ids[0]);
    assert_eq!(
        snap.node(child_ids[0]).unwrap().text.as_deref(),
        Some("Settings")
    );
    assert_eq!(
        snap.node(child_ids[1]).unwrap().class_name.as_deref(),
        Some("android.widget.ScrollView")
    );
    assert_eq!(
        snap.node(child_ids[2]).unwrap().class_name.as_deref(),
        Some("android.widget.EditText")
    );
    assert_eq!(
        snap.node(child_ids[3]).unwrap().class_name.as_deref(),
        Some("android.widget.Button")
    );

    // Pre-order: root, header, list, row_wifi, row_bt, input, apply.
    assert_eq!(snap.nodes[0].node_id, root.node_id);
    assert_eq!(snap.nodes[1].text.as_deref(), Some("Settings"));
    assert_eq!(snap.nodes[2].class_name.as_deref(), Some("android.widget.ScrollView"));
    assert_eq!(snap.nodes[3].text.as_deref(), Some("Wi-Fi"));
    assert_eq!(snap.nodes[4].text.as_deref(), Some("Bluetooth"));
    assert_eq!(snap.nodes[5].text.as_deref(), Some("Hello"));
    assert_eq!(snap.nodes[6].text.as_deref(), Some("Apply"));

    // Every node id is unique.
    let mut seen = std::collections::HashSet::new();
    for node in &snap.nodes {
        assert!(seen.insert(node.node_id), "duplicate node id {}", node.node_id);
        assert_eq!(node.window_id, 3);
        assert_eq!(node.package_name, PKG);
    }

    // State flags and view ids ride through verbatim.
    let wifi = snap
        .find_by_text("Wi-Fi")
        .into_iter()
        .find(|n| n.text.as_deref() == Some("Wi-Fi"))
        .unwrap();
    assert_eq!(wifi.node_id, snap.nodes[3].node_id);
    assert_eq!(wifi.content_description.as_deref(), Some("Wi-Fi toggle"));
    assert_eq!(wifi.view_id_resource_name.as_deref(), Some(ROW_ID));
    assert_eq!(wifi.bounds_in_screen, Rect::new(0, 200, 1080, 320));
    assert!(wifi.clickable);
    assert!(wifi.long_clickable);
    assert!(!wifi.scrollable);
    assert!(wifi.enabled);
    assert!(!wifi.focused);
    assert!(wifi.selected);
    assert!(wifi.checkable);
    assert!(wifi.checked);
    assert!(wifi.visible_to_user);

    let bt = snap
        .find_by_text("Bluetooth")
        .into_iter()
        .next()
        .unwrap();
    assert!(!bt.enabled);
    assert!(bt.checkable);
    assert!(!bt.checked);
    assert!(!bt.long_clickable);

    let list = snap
        .find_by_view_id("com.example.settings:id/list")
        .remove(0);
    assert!(list.scrollable);
    assert_eq!(list.child_ids.len(), 2);

    let input = snap
        .find_by_view_id("com.example.settings:id/input")
        .remove(0);
    assert!(input.focused);
    assert!(!input.selected);

    let apply = snap
        .find_by_view_id("com.example.settings:id/button")
        .remove(0);
    assert!(!apply.visible_to_user);
    assert_eq!(apply.text.as_deref(), Some("Apply"));

    let header = snap
        .find_by_view_id("com.example.settings:id/title")
        .remove(0);
    assert_eq!(header.content_description.as_deref(), Some("Settings header"));

    // Handle ids allocated by the builder line up with the snapshot order.
    let handle_id = |handle: usize| -> i64 {
        match handle {
            x if x == h.root => root.node_id,
            x if x == h.header => header.node_id,
            x if x == h.list => list.node_id,
            x if x == h.row_wifi => wifi.node_id,
            x if x == h.row_bt => bt.node_id,
            x if x == h.input => input.node_id,
            x if x == h.apply => apply.node_id,
            _ => unreachable!(),
        }
    };
    assert_eq!(
        snap.children_of(handle_id(h.list))
            .iter()
            .map(|n| n.node_id)
            .collect::<Vec<_>>(),
        vec![handle_id(h.row_wifi), handle_id(h.row_bt)]
    );
}

#[test]
fn parent_and_child_links_are_consistent() {
    let (tree, _h) = sample();
    let snap = AccessibilityNodeTree::build(&tree, 1, PKG);
    let root_id = snap.root_id.unwrap();

    for node in &snap.nodes {
        match node.parent_id {
            None => assert_eq!(node.node_id, root_id),
            Some(parent_id) => {
                let parent = snap.node(parent_id).expect("parent exists");
                assert!(
                    parent.child_ids.contains(&node.node_id),
                    "parent {} must list child {}",
                    parent_id,
                    node.node_id
                );
                assert_eq!(snap.parent_of(node.node_id).unwrap().node_id, parent_id);
            }
        }
        for child_id in &node.child_ids {
            let child = snap.node(*child_id).expect("child exists");
            assert_eq!(child.parent_id, Some(node.node_id));
        }
    }
    assert_eq!(snap.parent_of(root_id), None);
    assert!(snap.children_of(999_999).is_empty());
    assert!(snap.node(999_999).is_none());
    assert!(snap.children_of(snap.nodes.iter().find(|n| n.text.as_deref() == Some("Settings")).unwrap().node_id).is_empty());
}

#[test]
fn child_accessor_bounds_checks() {
    let (tree, _h) = sample();
    let snap = AccessibilityNodeTree::build(&tree, 1, PKG);
    let root = snap.root().unwrap();
    assert_eq!(root.child(0), root.child_ids.first().copied());
    assert_eq!(root.child(root.child_count()), None);
    assert_eq!(root.child(99), None);
}

#[test]
fn empty_tree_and_rootless_build() {
    let tree = FakeTree::new();
    let snap = AccessibilityNodeTree::build(&tree, 1, PKG);
    assert!(snap.root_id.is_none());
    assert!(snap.nodes.is_empty());
    assert!(snap.root().is_none());
    assert!(snap.find_by_text("x").is_empty());
    assert!(snap.find_by_view_id("x").is_empty());

    // A tree whose root is cleared still has reachable views, but nothing is
    // exposed because traversal starts at the root.
    let (mut tree, _h) = sample();
    tree.root = None;
    let snap = AccessibilityNodeTree::build(&tree, 1, PKG);
    assert!(snap.nodes.is_empty());
}

#[test]
fn cycle_in_view_tree_is_safe() {
    let mut tree = FakeTree::new();
    let root = tree.add(None, FakeView::new("root").view_id("root"));
    let child = tree.add(Some(root), FakeView::new("child").view_id("child"));
    // Child claims the root as its own child: a malformed cycle.
    tree.view_mut(child).children.push(root);
    // And the root lists the same child twice.
    tree.view_mut(root).children.push(child);

    let snap = AccessibilityNodeTree::build(&tree, 1, PKG);
    assert_eq!(snap.nodes.len(), 2);
    assert_eq!(snap.root().unwrap().child_ids.len(), 1);
    assert_eq!(snap.node(snap.root().unwrap().child_ids[0]).unwrap().view_id_resource_name.as_deref(), Some("child"));
    assert!(snap.node(snap.root().unwrap().child_ids[0]).unwrap().child_ids.is_empty());
}

#[test]
fn duplicate_children_are_visited_once() {
    let mut tree = FakeTree::new();
    let root = tree.add(None, FakeView::new("root"));
    let shared = tree.add(Some(root), FakeView::new("shared").text("Shared"));
    tree.view_mut(root).children.push(shared);
    let snap = AccessibilityNodeTree::build(&tree, 1, PKG);
    assert_eq!(snap.nodes.len(), 2);
    assert_eq!(snap.root().unwrap().child_ids.len(), 1);
    assert_eq!(snap.find_by_text("shared").len(), 1);
}

#[test]
fn node_ids_remain_stable_across_refreshes() {
    let (mut bridge, h, ids) = bridge_and_ids();
    assert_eq!(ids.len(), 7);
    // First id is 1 and ids are consecutive.
    assert_eq!(ids[0], 1);
    for (i, id) in ids.iter().enumerate() {
        assert_eq!(*id, (i + 1) as i64);
    }

    // Rebuilding an unchanged tree yields the same ids.
    let before: Vec<i64> = bridge.build_tree().nodes.iter().map(|n| n.node_id).collect();
    assert_eq!(before, ids);

    // Mutating a view keeps its id and refreshes the snapshot.
    bridge.view_tree_mut().view_mut(h.input).text = Some("Changed".into());
    let after = bridge.build_tree();
    assert_eq!(after.nodes.iter().map(|n| n.node_id).collect::<Vec<_>>(), ids);
    let input_id = ids[5];
    assert_eq!(after.node(input_id).unwrap().text.as_deref(), Some("Changed"));

    // A newly added view gets a fresh id without disturbing existing ones.
    let extra = bridge
        .view_tree_mut()
        .add(Some(h.list), FakeView::new("android.widget.TextView").text("Extra"));
    let (extra_id, old_ids_present) = {
        let after = bridge.build_tree();
        let extra_id = after
            .nodes
            .iter()
            .find(|n| n.text.as_deref() == Some("Extra"))
            .unwrap()
            .node_id;
        let old_ids_present = ids.iter().all(|id| after.node(*id).is_some());
        (extra_id, old_ids_present)
    };
    assert_eq!(extra_id, 8);
    assert!(old_ids_present);
    assert_eq!(bridge.node_id_for(extra), Some(extra_id));
}

// ---------------------------------------------------------------------------
// Search
// ---------------------------------------------------------------------------

#[test]
fn find_by_text_matches_text_and_content_description_case_insensitively() {
    let (tree, _h) = sample();
    let snap = AccessibilityNodeTree::build(&tree, 1, PKG);

    // Matches the header text.
    let settings = snap.find_by_text("settings");
    assert_eq!(settings.len(), 1);
    assert_eq!(settings[0].text.as_deref(), Some("Settings"));

    // Case-insensitive.
    let upper = snap.find_accessibility_node_infos_by_text("WIFI");
    // "Wi-Fi" does not contain "wifi" (hyphen), so use the content description.
    assert!(upper.is_empty());
    let hyphen = snap.find_accessibility_node_infos_by_text("wi-fi");
    assert_eq!(hyphen.len(), 1);
    assert_eq!(hyphen[0].text.as_deref(), Some("Wi-Fi"));

    // Matches content description only ("header" appears in "Settings header").
    let header = snap.find_by_text("HEADER");
    assert_eq!(header.len(), 1);
    assert_eq!(
        header[0].view_id_resource_name.as_deref(),
        Some("com.example.settings:id/title")
    );

    // Matches both rows through their content descriptions, in document order.
    let toggles = snap.find_by_text("toggle");
    assert_eq!(toggles.len(), 2);
    assert_eq!(toggles[0].text.as_deref(), Some("Wi-Fi"));
    assert_eq!(toggles[1].text.as_deref(), Some("Bluetooth"));

    // Matches a substring of a button description.
    let apply = snap.find_by_text("changes");
    assert_eq!(apply.len(), 1);
    assert_eq!(apply[0].text.as_deref(), Some("Apply"));

    // No match / empty query.
    assert!(snap.find_by_text("no-such-label").is_empty());
    assert!(snap.find_by_text("").is_empty());
}

#[test]
fn find_by_text_from_restricts_to_subtree() {
    let (tree, h) = sample();
    let snap = AccessibilityNodeTree::build(&tree, 1, PKG);
    let list_id = snap
        .find_by_view_id("com.example.settings:id/list")
        .remove(0)
        .node_id;

    // "Settings" lives outside the list subtree.
    assert!(snap
        .find_accessibility_node_infos_by_text_from(list_id, "settings")
        .is_empty());
    // "toggle" matches both rows inside it.
    assert_eq!(
        snap.find_accessibility_node_infos_by_text_from(list_id, "toggle")
            .len(),
        2
    );
    // Searching from the header's own subtree finds the header itself.
    let header_id = snap
        .find_by_view_id("com.example.settings:id/title")
        .remove(0)
        .node_id;
    assert_eq!(
        snap.find_accessibility_node_infos_by_text_from(header_id, "settings")
            .len(),
        1
    );
    // Unknown root yields nothing.
    assert!(snap
        .find_accessibility_node_infos_by_text_from(4242, "settings")
        .is_empty());

    // The fake handle for the list maps to the same node.
    let _ = h;
}

#[test]
fn find_by_view_id_is_exact_and_returns_all_matches() {
    let (tree, h) = sample();
    let snap = AccessibilityNodeTree::build(&tree, 1, PKG);

    let rows = snap.find_by_view_id(ROW_ID);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].text.as_deref(), Some("Wi-Fi"));
    assert_eq!(rows[1].text.as_deref(), Some("Bluetooth"));
    assert_eq!(rows[0].node_id, snap.nodes[h.row_wifi].node_id);
    assert_eq!(rows[1].node_id, snap.nodes[h.row_bt].node_id);

    // Partial / wrong-case ids do not match: the lookup is exact.
    assert!(snap.find_by_view_id("row").is_empty());
    assert!(snap.find_by_view_id("com.example.settings:id/ROW").is_empty());
    assert!(snap
        .find_accessibility_node_infos_by_view_id("com.example.settings:id/row_title")
        .is_empty());
    assert!(snap.find_by_view_id("").is_empty());

    // Single match.
    let button = snap.find_by_view_id("com.example.settings:id/button");
    assert_eq!(button.len(), 1);
    assert_eq!(button[0].text.as_deref(), Some("Apply"));

    // Subtree-restricted search: the row id matches both rows under the list.
    let list_id = snap.nodes[h.list].node_id;
    let inside = snap.find_accessibility_node_infos_by_view_id_from(list_id, ROW_ID);
    assert_eq!(inside.len(), 2);
    let header_id = snap.nodes[h.header].node_id;
    assert!(snap
        .find_accessibility_node_infos_by_view_id_from(header_id, ROW_ID)
        .is_empty());
    assert!(snap
        .find_accessibility_node_infos_by_view_id_from(4242, ROW_ID)
        .is_empty());
}

// ---------------------------------------------------------------------------
// Action dispatch + events
// ---------------------------------------------------------------------------

#[test]
fn click_action_dispatches_and_emits_view_clicked() {
    let (mut bridge, h, ids) = bridge_and_ids();
    let wifi_id = ids[3];

    assert!(bridge.perform_action(wifi_id, AccessibilityAction::Click));
    assert_eq!(bridge.view_tree().view(h.row_wifi).click_count, 1);

    let events = bridge.events();
    assert_eq!(events.len(), 1);
    let event = &events[0];
    assert_eq!(event.event_type, TYPE_VIEW_CLICKED);
    assert_eq!(event.event_time, 1);
    assert_eq!(event.window_id, 7);
    assert_eq!(event.package_name, PKG);
    assert_eq!(event.source_node_id, Some(wifi_id));
    assert_eq!(event.class_name.as_deref(), Some("android.widget.CheckBox"));
    assert_eq!(event.text.as_deref(), Some("Wi-Fi"));
    assert_eq!(event.content_description.as_deref(), Some("Wi-Fi toggle"));
    assert_eq!(event.view_id_resource_name.as_deref(), Some(ROW_ID));

    // Second click increments the count and event clock.
    assert!(bridge.perform_action(wifi_id, AccessibilityAction::Click));
    assert_eq!(bridge.view_tree().view(h.row_wifi).click_count, 2);
    assert_eq!(bridge.events().len(), 2);
    assert_eq!(bridge.events()[1].event_time, 2);
}

#[test]
fn action_rejected_by_view_emits_no_event() {
    let (mut bridge, h, ids) = bridge_and_ids();
    let header_id = ids[1];
    let root_id = ids[0];

    // Header and root are not clickable.
    assert!(!bridge.perform_action(header_id, AccessibilityAction::Click));
    assert!(!bridge.perform_action(root_id, AccessibilityAction::Click));
    assert!(bridge.events().is_empty());
    assert_eq!(bridge.view_tree().view(h.header).click_count, 0);

    // The disabled row rejects clicks even though it is marked clickable.
    let bt_id = ids[4];
    assert!(!bridge.perform_action(bt_id, AccessibilityAction::Click));
    assert_eq!(bridge.view_tree().view(h.row_bt).click_count, 0);
    assert!(bridge.events().is_empty());

    // Unknown node ids are rejected before touching the view tree.
    assert!(!bridge.perform_action(9_999, AccessibilityAction::Click));
    assert!(bridge.events().is_empty());
}

#[test]
fn action_requires_a_built_snapshot() {
    let (tree, _h) = sample();
    let mut bridge = AccessibilityBridge::new(tree, 1, PKG);
    assert!(!bridge.perform_action(1, AccessibilityAction::Click));
    assert!(bridge.events().is_empty());
    assert!(bridge.snapshot().is_none());

    // Once built, node 1 (the root) exists but is not clickable.
    let _ = bridge.build_tree();
    assert!(!bridge.perform_action(1, AccessibilityAction::Click));
    assert!(bridge.events().is_empty());
}

#[test]
fn long_click_and_scroll_actions() {
    let (mut bridge, h, ids) = bridge_and_ids();
    let wifi_id = ids[3];
    let list_id = ids[2];

    assert!(bridge.perform_action(wifi_id, AccessibilityAction::LongClick));
    assert_eq!(bridge.view_tree().view(h.row_wifi).long_click_count, 1);
    let event = bridge.pop_event().unwrap();
    assert_eq!(event.event_type, TYPE_VIEW_LONG_CLICKED);
    assert_eq!(event.source_node_id, Some(wifi_id));
    assert_eq!(event.class_name.as_deref(), Some("android.widget.CheckBox"));
    assert!(bridge.events().is_empty());

    // Long click on the non-long-clickable input is rejected.
    let input_id = ids[5];
    assert!(!bridge.perform_action(input_id, AccessibilityAction::LongClick));
    assert!(bridge.events().is_empty());

    // Scroll on the scrollable list.
    assert!(bridge.perform_action(list_id, AccessibilityAction::ScrollForward));
    assert_eq!(bridge.view_tree().view(h.list).scroll_y, 100);
    let event = bridge.pop_event().unwrap();
    assert_eq!(event.event_type, TYPE_VIEW_SCROLLED);
    assert_eq!(event.class_name.as_deref(), Some("android.widget.ScrollView"));
    assert_eq!(event.source_node_id, Some(list_id));

    assert!(bridge.perform_action(list_id, AccessibilityAction::ScrollBackward));
    assert_eq!(bridge.view_tree().view(h.list).scroll_y, 0);
    assert_eq!(bridge.pop_event().unwrap().event_type, TYPE_VIEW_SCROLLED);

    // Scroll on a non-scrollable node is rejected and emits nothing.
    assert!(!bridge.perform_action(wifi_id, AccessibilityAction::ScrollForward));
    assert!(bridge.events().is_empty());
}

#[test]
fn set_text_action_updates_snapshot_and_emits_text_changed() {
    let (mut bridge, h, ids) = bridge_and_ids();
    let input_id = ids[5];

    assert!(bridge.perform_action(
        input_id,
        AccessibilityAction::SetText("Goodbye".into())
    ));
    assert_eq!(bridge.view_tree().view(h.input).text.as_deref(), Some("Goodbye"));

    // The snapshot was refreshed as part of the action.
    assert_eq!(
        bridge.snapshot().unwrap().node(input_id).unwrap().text.as_deref(),
        Some("Goodbye")
    );
    let event = bridge.pop_event().unwrap();
    assert_eq!(event.event_type, TYPE_VIEW_TEXT_CHANGED);
    assert_eq!(event.source_node_id, Some(input_id));
    assert_eq!(event.text.as_deref(), Some("Goodbye"));
    assert_eq!(event.class_name.as_deref(), Some("android.widget.EditText"));

    // Clearing the text works too.
    assert!(bridge.perform_action(input_id, AccessibilityAction::SetText(String::new())));
    assert_eq!(bridge.snapshot().unwrap().node(input_id).unwrap().text.as_deref(), Some(""));

    // Non-editable views reject SetText.
    let wifi_id = ids[3];
    assert!(!bridge.perform_action(wifi_id, AccessibilityAction::SetText("nope".into())));
    assert_eq!(bridge.view_tree().view(h.row_wifi).text.as_deref(), Some("Wi-Fi"));
    assert_eq!(bridge.events().len(), 1); // only the pending empty-text event
}

#[test]
fn focus_action_moves_focus_and_emits_view_focused() {
    let (mut bridge, h, ids) = bridge_and_ids();
    let input_id = ids[5];
    let apply_id = ids[6];

    assert!(bridge.snapshot().unwrap().node(input_id).unwrap().focused);
    assert!(!bridge.snapshot().unwrap().node(apply_id).unwrap().focused);

    assert!(bridge.perform_action(apply_id, AccessibilityAction::Focus));
    assert!(bridge.view_tree().view(h.apply).focused);
    assert!(!bridge.view_tree().view(h.input).focused);

    // Snapshot reflects the moved focus.
    let snap = bridge.snapshot().unwrap();
    assert!(!snap.node(input_id).unwrap().focused);
    assert!(snap.node(apply_id).unwrap().focused);

    let event = bridge.pop_event().unwrap();
    assert_eq!(event.event_type, TYPE_VIEW_FOCUSED);
    assert_eq!(event.source_node_id, Some(apply_id));
    assert_eq!(event.class_name.as_deref(), Some("android.widget.Button"));
    assert_eq!(event.text.as_deref(), Some("Apply"));

    // Focus on a disabled view is rejected by the view.
    let bt_id = ids[4];
    assert!(!bridge.perform_action(bt_id, AccessibilityAction::Focus));
    assert!(bridge.events().is_empty());
}

#[test]
fn content_changed_and_generic_events_are_queued_in_order() {
    let (mut bridge, _h, ids) = bridge_and_ids();
    let root_id = ids[0];
    let list_id = ids[2];
    let header_id = ids[1];

    assert!(bridge.notify_content_changed(root_id));
    assert!(bridge.send_event(TYPE_WINDOW_CONTENT_CHANGED, list_id));
    assert!(bridge.notify_content_changed(header_id));

    let events = bridge.drain_events();
    assert_eq!(events.len(), 3);
    assert!(events.iter().all(|e| e.event_type == TYPE_WINDOW_CONTENT_CHANGED));
    assert_eq!(events[0].source_node_id, Some(root_id));
    assert_eq!(events[1].source_node_id, Some(list_id));
    assert_eq!(events[2].source_node_id, Some(header_id));
    assert_eq!(events[0].event_time, 1);
    assert_eq!(events[1].event_time, 2);
    assert_eq!(events[2].event_time, 3);
    assert_eq!(events[2].text.as_deref(), Some("Settings"));
    assert_eq!(
        events[2].view_id_resource_name.as_deref(),
        Some("com.example.settings:id/title")
    );

    // The queue is drained; the clock keeps increasing.
    assert!(bridge.events().is_empty());
    assert!(bridge.pop_event().is_none());
    assert!(bridge.notify_content_changed(root_id));
    assert_eq!(bridge.pop_event().unwrap().event_time, 4);

    // Unknown node ids produce nothing.
    assert!(!bridge.notify_content_changed(123_456));
    assert!(!bridge.send_event(TYPE_VIEW_CLICKED, 123_456));
    assert!(bridge.events().is_empty());
}

#[test]
fn mixed_actions_and_events_interleave_in_order() {
    let (mut bridge, _h, ids) = bridge_and_ids();
    let wifi_id = ids[3];
    let list_id = ids[2];

    assert!(bridge.notify_content_changed(list_id));
    assert!(bridge.perform_action(wifi_id, AccessibilityAction::Click));
    assert!(bridge.perform_action(wifi_id, AccessibilityAction::LongClick));
    let events = bridge.drain_events();
    let types: Vec<i32> = events.iter().map(|e| e.event_type).collect();
    assert_eq!(
        types,
        vec![
            TYPE_WINDOW_CONTENT_CHANGED,
            TYPE_VIEW_CLICKED,
            TYPE_VIEW_LONG_CLICKED
        ]
    );
    assert_eq!(
        events.iter().map(|e| e.event_time).collect::<Vec<_>>(),
        vec![1, 2, 3]
    );
}

// ---------------------------------------------------------------------------
// Accessibility enabled state
// ---------------------------------------------------------------------------

#[test]
fn disabled_accessibility_suppresses_actions_and_events() {
    let (mut bridge, h, ids) = bridge_and_ids();
    let wifi_id = ids[3];
    let list_id = ids[2];

    assert!(bridge.is_enabled());
    bridge.set_enabled(false);
    assert!(!bridge.is_enabled());

    // No action reaches the view tree.
    assert!(!bridge.perform_action(wifi_id, AccessibilityAction::Click));
    assert!(!bridge.perform_action(wifi_id, AccessibilityAction::LongClick));
    assert!(!bridge.perform_action(list_id, AccessibilityAction::ScrollForward));
    assert_eq!(bridge.view_tree().view(h.row_wifi).click_count, 0);
    assert_eq!(bridge.view_tree().view(h.row_wifi).long_click_count, 0);
    assert_eq!(bridge.view_tree().view(h.list).scroll_y, 0);

    // No explicit events either.
    assert!(!bridge.notify_content_changed(wifi_id));
    assert!(!bridge.send_event(TYPE_VIEW_CLICKED, wifi_id));
    assert!(bridge.events().is_empty());

    // Building snapshots still works while disabled (useful for diagnostics).
    assert_eq!(bridge.build_tree().nodes.len(), 7);

    // Re-enabling restores dispatch and event generation.
    bridge.set_enabled(true);
    assert!(bridge.perform_action(wifi_id, AccessibilityAction::Click));
    assert_eq!(bridge.view_tree().view(h.row_wifi).click_count, 1);
    assert_eq!(bridge.events().len(), 1);
    assert_eq!(bridge.events()[0].event_type, TYPE_VIEW_CLICKED);
}

#[test]
fn disabling_does_not_drop_already_queued_events() {
    let (mut bridge, _h, ids) = bridge_and_ids();
    assert!(bridge.notify_content_changed(ids[0]));
    bridge.set_enabled(false);
    assert!(!bridge.notify_content_changed(ids[0]));
    let events = bridge.drain_events();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event_type, TYPE_WINDOW_CONTENT_CHANGED);
}

// ---------------------------------------------------------------------------
// Removed nodes / edge cases
// ---------------------------------------------------------------------------

#[test]
fn actions_on_removed_nodes_are_rejected_after_rebuild() {
    let (mut bridge, h, ids) = bridge_and_ids();
    let bt_id = ids[4];

    bridge.view_tree_mut().detach(h.row_bt);
    let after = bridge.build_tree();
    assert_eq!(after.nodes.len(), 6);
    assert!(after.node(bt_id).is_none());

    // The old id is no longer actionable, even if the view handle still exists.
    assert!(!bridge.perform_action(bt_id, AccessibilityAction::Click));
    assert!(!bridge.notify_content_changed(bt_id));
    assert!(bridge.events().is_empty());

    // Surviving nodes keep their ids and still work.
    assert!(bridge.perform_action(ids[3], AccessibilityAction::Click));
    assert_eq!(bridge.view_tree().view(h.row_wifi).click_count, 1);
}

#[test]
fn builder_clear_reallocates_ids() {
    let mut builder: AccessibilityTreeBuilder<FakeTree> = AccessibilityTreeBuilder::new();
    let (tree, _h) = sample();
    let first = builder.build(&tree);
    assert!(builder.node_id_of(0).is_some());
    assert_eq!(builder.source_node(1), Some(0));
    assert_eq!(builder.window_id(), 0);
    assert_eq!(builder.package_name(), "");

    builder.set_window(2, PKG);
    builder.clear();
    assert_eq!(builder.node_id_of(0), None);
    assert_eq!(builder.source_node(1), None);
    let second = builder.build(&tree);
    assert_eq!(second.window_id, 2);
    assert_eq!(second.package_name, PKG);
    assert_eq!(
        first.nodes.iter().map(|n| n.node_id).collect::<Vec<_>>(),
        second.nodes.iter().map(|n| n.node_id).collect::<Vec<_>>()
    );
}

#[test]
fn builder_with_window_and_default() {
    let (tree, _h) = sample();
    let builder: AccessibilityTreeBuilder<FakeTree> = AccessibilityTreeBuilder::default();
    assert_eq!(builder.window_id(), 0);
    let mut builder = builder.with_window(11, "com.example.app");
    assert_eq!(builder.window_id(), 11);
    assert_eq!(builder.package_name(), "com.example.app");
    let snap = builder.build(&tree);
    assert_eq!(snap.window_id, 11);
    assert_eq!(snap.package_name, "com.example.app");
    assert!(snap.nodes.iter().all(|n| n.window_id == 11 && n.package_name == "com.example.app"));
}

#[test]
fn view_tree_mutators_are_visible_to_bridge() {
    let (mut bridge, h, ids) = bridge_and_ids();
    let input_id = ids[5];

    bridge.view_tree_mut().view_mut(h.input).text = Some("Edited".into());
    assert!(bridge.perform_action(input_id, AccessibilityAction::Focus));
    let event = bridge.pop_event().unwrap();
    assert_eq!(event.event_type, TYPE_VIEW_FOCUSED);
    assert_eq!(event.text.as_deref(), Some("Edited"));
    assert_eq!(bridge.window_id(), 7);
    assert_eq!(bridge.package_name(), PKG);
}
