# M4 measure/layout callbacks

The stub `android.view.View` now implements the real Android measure/layout
callback flow instead of plain size setters, and `src/measure.rs` drives it.

## Stub framework

`framework/src/android/view/View.java`:

- Fields `mMeasuredWidth`/`mMeasuredHeight` (existing `measuredWidth`/
  `measuredHeight`) plus `left`/`top`/`right`/`bottom`.
- `measure(wSpec, hSpec)` calls `onMeasure(wSpec, hSpec)`.
- Default `onMeasure` sets
  `getDefaultSize(getSuggestedMinimumWidth/Height(), spec)`.
- `layout(l, t, r, b)` stores the rectangle, computes `changed`, and calls
  `onLayout(changed, l, t, r, b)`; base `onLayout` is a no-op.
- `getLeft/getTop/getRight/getBottom`, `getWidth/getHeight` return the stored
  rectangle (`right - left`, `bottom - top`).
- `MeasureSpec` constants (`EXACTLY=1073741824`, `AT_MOST=-2147483648`,
  `UNSPECIFIED=0`) and `makeMeasureSpec/getMode/getSize` were already present,
  as were `resolveSize`/`getDefaultSize`/`resolveSizeAndState`.
- `ViewGroup` keeps its no-op `onLayout` override; its empty `onMeasure` was
  removed so groups inherit `View.onMeasure`.

`framework/android_stubs.jar` and `framework/android_stubs.dex` were rebuilt
(javac --release 8, D8 `--min-api 37`).

## Runtime dispatch (`src/measure.rs`)

- `measure_node` calls `View.measure(II)` on every node with Android-style
  specs: explicit dimension or MATCH_PARENT -> `EXACTLY`, WRAP_CONTENT ->
  `AT_MOST` against the available parent area; forced sizes (root, weight
  distribution, MATCH_PARENT tightening) -> `EXACTLY`.
- Application classes (descriptors outside `Landroid/`, `Ljava/`, ...) that
  declare `onMeasure(II)V` are treated as real overrides: their
  `getMeasuredWidth()/getMeasuredHeight()` values replace the heuristic size
  (falling back to the heuristic if they report 0).
- Stub views keep the heuristic results and publish them through
  `setMeasuredDimension`, so `getMeasuredWidth()` matches the reported node.
- `measure_nodes` then runs `layout_node`, which calls `View.layout(IIII)`
  with the parent-relative heuristic rectangle. When an application class
  overrides `onLayout(ZIIII)V`, its callback is trusted to position the
  children: their rectangles are read back from
  `getLeft/getTop/getWidth/getHeight` instead of being overwritten. Stub
  parents still receive heuristic child placement.
- `measure_tree`/`measure_nodes` signatures and the requested-size root
  `Rect` are unchanged; existing heuristic behavior is preserved for stub
  views.

## Fixture and test

- `tests/java_src/m4_callbacks/com/example/m4callbacks/`
  - `MyBox extends View`: `onMeasure` calls `setMeasuredDimension(40, 30)`
    and logs the incoming specs; `onLayout` logs its rectangle.
  - `MyFrame extends FrameLayout`: `onLayout` places children starting at
    `(12, 20)`, 4px apart, and logs the parent rectangle.
  - `CallbacksActivity`: content view `MyFrame(MyBox, TextView("Hi"))`.
- `scripts/build_m4_callbacks_apk.py` builds `tests/fixtures/m4_callbacks.apk`.
- `tests/m4_callbacks.rs` asserts the callback log lines
  (`box-onMeasure AT_MOST:300 AT_MOST:400`,
  `frame-onLayout 0,0,300,400 count=2`, `box-onLayout 12,20,52,50 40x30`),
  measured sizes (`MyBox` 40x30), layout rectangles from `MyFrame.onLayout`
  (`MyBox` at 12,20; heuristic `TextView` at 56,20 16x20), and that the real
  view getters agree.
