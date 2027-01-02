# ViewRoot / DecorView window pipeline

`runtime/src/view_root.rs` adds the host-side window pipeline that sits between
an activity's VM view tree and the software renderer/input layers:

```
layout_xml / inflater / app code
        │  VM view objects (View/ViewGroup/TextView/...)
        ▼
ViewRootImpl::attach_content ──► DecorView
        │                          └─ content container id 0x01020002
        │                             └─ app content view
        ▼
measure::measure_nodes  (measure + layout callbacks, layout rects)
        ▼
ui_skia::Canvas  (backgrounds, text, clipping, scroll, window transform)
        ▼
to_rgba() / to_png()
        │
        └─ same geometry ─► HitTarget regions ─► input::TouchDispatcher
```

The stub `View.setBackgroundColor`/`setTextColor` are no-ops, so the host
stores those colors in view fields (`backgroundColor`, `textColor`). Use
`set_view_background_color` / `set_view_text_color`, or a `ColorDrawable`
installed through `View.setBackground`, which the renderer also understands.

## DecorView and android.R.id.content

- `ANDROID_CONTENT_ID = 0x01020002` (also `DecorView::CONTENT_ID`).
- `build_decor_view(vm, Some(&content))` creates two stub container views
  (`LinearLayout` in the current framework stub DEX, which is also used as a
  single-child window container): the DecorView root and a content container
  with id `0x01020002`. The content container is added to the DecorView and the
  app content view is added to the content container. Existing LayoutParams on
  the app content view are reused; otherwise it gets `MATCH_PARENT`.
- `ViewRootImpl::attach_content(vm, content)` builds that tree, records the
  values and calls `attach(vm)`. `attach_decor` accepts an already-built
  `DecorView`; `attach_root` attaches an arbitrary view tree without wrapping
  it (and still finds a `0x01020002` node if present).
- `decor_view()`, `content_container()` and `content_view()` expose the
  stored view handles. `root_view()` is the effective measure/draw root.

## Attach/detach and request flags

`ViewRootImpl` owns:

- `attached`, set by `attach` and cleared by `detach`;
- `layout_requested` and `invalidate_requested` flags.

`attach` sets attached, dispatches `onAttachedToWindow` through the tree (when
the stub/application class declares it) and calls `request_layout()`.
`detach` dispatches `onDetachedFromWindow` best-effort, clears attach state and
drops the cached layout. `draw`/`traverse`/`hit_regions` on a detached root
return an error.

- `request_layout()` sets both flags.
- `invalidate()` sets only `invalidate_requested`.
- `traverse(vm)` runs a layout pass only when `layout_requested` (or no layout
  exists) and clears `layout_requested`.
- `draw(vm)` calls `traverse`, paints the frame, clears `invalidate_requested`
  and increments `draw_count`. `layout_count`/`draw_count` provide visibility
  for tests and frame pacing.
- `set_size` and `set_transform` update state and raise the appropriate flags.
- `take_layout_request` / `take_invalidate_request` / `clear_requests` are
  available for hosts that schedule traversals themselves.

## Measure/layout and drawing

`perform_layout` calls the existing `measure::measure_nodes` with the window
width/height, which invokes `View.measure`/`View.layout`/`onMeasure`/`onLayout`
callbacks and returns absolute `LayoutNodeInfo` rectangles in preorder.

The draw walk pairs that preorder layout list with the VM view tree:

- `GONE` views and subtrees do not appear in layout and are skipped.
- `INVISIBLE` views keep their layout space but neither they nor their
  descendants are drawn or hit-tested.
- Background is painted from the `backgroundColor` field, an integer
  `background`, or a `ColorDrawable` returned by `getBackground`.
- Text (`getText`, `getTextSize`, `getCurrentTextColor`/`textColor`) is drawn
  with the `ui_skia` 5x7 bitmap font scaled from the text size; padding offsets
  the glyph origin.
- Children are clipped to the parent's visual rectangle (Android
  `clipChildren` default), then drawn in child order.
- `getScrollX`/`getScrollY` offsets descendants (not the view's own
  background); scroll combined with the ancestor clip is applied consistently
  to draw and hit testing.

Drawing happens in view coordinates through a `WindowTransform`:
`window = view * scale + offset`. `Canvas` is created at the transformed
surface size; transparent pixels remain unless `set_window_background(Some(c))`
was called. `to_rgba()` returns straight-alpha RGBA8888 and `to_png()` the
8-bit RGB PNG; `render_rgba`/`render_png` wrap the full traverse+draw path.

## Hit testing and TouchDispatcher

`hit_regions(vm)` walks the same visibility/scroll/clip rules and returns
`HitTarget`s in draw order (parents before children):

- `view_id` is the view's `getId()` value; `target` is that id as `u32`.
- Views with id 0 get a synthetic target with bit 31 set derived from the
  preorder layout index, so they remain addressable.
- `view_rect` is the visible, clipped rectangle in view space; `window_rect`
  is the same rectangle mapped through `WindowTransform`.

`sync_touch_dispatcher(vm, &mut TouchDispatcher)` installs the `window_rect`
list with `TouchDispatcher::set_regions`. Because `TouchDispatcher` checks
regions in reverse insertion order, the last drawn (topmost) view wins.
`dispatch_touch(vm, &mut dispatcher, event)` syncs and dispatches one
window-space `MotionEvent`, returning the normal `DispatchResult` with target
and gesture output. `hit_test(vm, x, y)` takes view-space coordinates and
`hit_test_window` takes window/surface coordinates.

## Using it from Activity / AppSession

`AppSession` already exposes the activity's content view through
`Activity.contentView` (or `Landroid/app/Activity;->contentView`). A host
window can be attached once the activity has created its content:

```rust
use minidex_runtime::view_root::ViewRootImpl;

let content = session
    .vm
    .get_object_field(&session.activity, "contentView")
    .or_else(|| {
        session.vm.get_object_field(
            &session.activity,
            "Landroid/app/Activity;->contentView:Landroid/view/View;",
        )
    })
    .expect("activity contentView");

let mut root = ViewRootImpl::new(display_width, display_height);
root.set_window_background(Some(ui_skia::Color::WHITE));
root.attach_content(&mut session.vm, content)?;

// Frame loop:
root.request_layout(); // after input/resize/state changes
let canvas = root.draw(&mut session.vm)?; // traverse + render
let rgba = canvas.to_rgba();
let png = canvas.to_png();

// Touch input:
let mut dispatcher = input::TouchDispatcher::new(input::TouchConfig::default());
let result = root.dispatch_touch(&mut session.vm, &mut dispatcher, event)?;
// result.target / result.gestures; then call session.click(id) or the app's
// own listener path for the hit target.
```

`Activity.setContentView` writes `contentView` directly in the stub; instead
of replacing that flow, the host can attach the content after creation or call
`root.set_content_view(vm, new_view)` when the activity swaps content. For an
APK launched with `AppSession::launch`, the inflated tree already comes from
`layout_xml`/`inflater`, so no layout XML parsing is duplicated here. Text
snapshots (`render::render_text`/`render_html`) remain available alongside the
pixel path.

## Verification

`runtime/tests/view_root.rs` builds synthetic trees from `STUB_DEX` and covers:

- DecorView/content-container id `0x01020002` and `findViewById`;
- measure/layout rects, background + text drawing, RGBA and PNG output;
- requestLayout/invalidate flag transitions and size/transform invalidation;
- scroll offsets in draw and hit testing, and TouchDispatcher tap routing;
- INVISIBLE layout space/GONE omission in draw, layout and hit tests;
- ancestor clipping and a scaled/offset `WindowTransform` for draw and input;
- `ColorDrawable` backgrounds, `set_content_view` replacement and detach/attach.

All 8 tests pass via `cargo test --test view_root` (verified while the shared
target was busy using a temporary target dir, since removed).
