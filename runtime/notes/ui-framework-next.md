# UI framework stubs, next slice

Clean-room pure-Java stubs added to `framework/src` and bundled into
`android_stubs.jar` / `android_stubs.dex` (D8, `--min-api 37`, container flag).
No existing class files were moved except the generated no-op
`BitmapFactory`, which was replaced by a real implementation under
`src/android/graphics/`.

## AndroidX RecyclerView

`androidx.recyclerview.widget.RecyclerView` (extends `ViewGroup`):

- `Adapter<VH>` (abstract), `ViewHolder` (abstract), `AdapterDataObserver`,
  `AdapterDataObservable`, `Recycler`, `State`, `LayoutManager` (abstract),
  `ItemAnimator` (abstract no-op contract), `ItemDecoration`, `SmoothScroller`,
  `OnScrollListener`, `OnItemTouchListener`, `SimpleOnItemTouchListener`,
  `OnChildAttachStateChangeListener`, `LayoutParams`.
- `setAdapter` / `swapAdapter` / `getAdapter`, `setLayoutManager` /
  `getLayoutManager`, `setItemAnimator` / `getItemAnimator`,
  `setHasFixedSize`, `addOnScrollListener` / `removeOnScrollListener`,
  `addOnItemTouchListener` / `removeOnItemTouchListener`,
  `addItemDecoration` / `removeItemDecoration` / `getItemDecorationCount`,
  `getRecycledViewPool` (returns the `Recycler`).
- Adapter notifications: `notifyDataSetChanged`, `notifyItemChanged`,
  `notifyItemRangeChanged`, `notifyItemInserted`, `notifyItemRangeInserted`,
  `notifyItemRemoved`, `notifyItemRangeRemoved`, `notifyItemMoved`, plus
  `setHasStableIds`. Each notification marks the cache dirty, relayouts when
  the view already has a size, and notifies scroll listeners when scrolling.
- Layout: `onMeasure`/`onLayout` fill from `Recycler.getViewForPosition`
  (which calls `Adapter.createViewHolder` / `bindViewHolder`), cache holders
  by position, and add the item views as real children so `findViewById` and
  `session.click(id)` reach them. `RecyclerView.onTouchEvent` also resolves
  `ACTION_UP` to the child under the pointer and calls `performClick()`, so an
  `OnClickListener` installed on `holder.itemView` receives the click.
- Scrolling: `scrollToPosition`, `smoothScrollToPosition`,
  `scrollToPositionWithOffset`, `scrollBy`, `getScrollState`, `stopScroll`,
  `findChildViewUnder`, `getChildAdapterPosition`, `findViewHolderForAdapterPosition`,
  and `dispatchOnScrolled` for listeners.
- Item click options: either set a click listener on `holder.itemView`
  (standard) or register a `RecyclerView.OnItemTouchListener`.

Layout managers:

- `androidx.recyclerview.widget.LinearLayoutManager` — vertical default,
  horizontal via orientation, `setReverseLayout`/`setStackFromEnd` flags,
  `scrollToPosition`, `scrollToPositionWithOffset`, `smoothScrollToPosition`,
  `findFirstVisibleItemPosition`, `findLastVisibleItemPosition`,
  `findFirstCompletelyVisibleItemPosition`, `compute*Scroll*`.
- `androidx.recyclerview.widget.GridLayoutManager` — `getSpanCount`/
  `setSpanCount`, `SpanSizeLookup` (span size, span index, span group) and
  layouts rows/columns by span.
- `androidx.recyclerview.widget.DefaultItemAnimator` — concrete no-op
  `ItemAnimator` (durations stored, animations finish immediately).

Items are laid out using their measured size (fixed `LayoutParams` height,
or 48px fallback for a zero-height item); `MATCH_PARENT` crosses the parent
on the cross axis.

## AndroidX ConstraintLayout

`androidx.constraintlayout.widget.ConstraintLayout` (extends `ViewGroup`):

- `LayoutParams` carries all common anchors (`left/right/start/end/top/bottom`,
  `baseline*`), biases, margins + gone margins, `dimensionRatio`,
  `constrainedWidth/Height`, guide fields, visibility and alpha.
- `onMeasure` normalizes layout params, measures children per their
  `width`/`height` (fixed → `EXACTLY`, `MATCH_PARENT`, `0`/match-constraints →
  `AT_MOST`), then runs a bounded Jacobi constraint solver (`solve`) over the
  parent box: single-side anchors, both-side anchors (bias distribution, and
  width/height stretch when `layoutParams.width/height == 0`), parent anchors
  via id `0` (`PARENT_ID`), baseline treated as bottom, gone children
  collapsed. `onLayout` re-solves against the final bounds and lays children
  out. Solver iterations cap at `min(16, childCount + 4)` so circular
  constraints terminate.

`androidx.constraintlayout.widget.ConstraintSet`:

- `clone(ConstraintSet|ConstraintLayout)`, `load` (no-op), `applyTo`,
  `connect(startId, side, endId, side[, margin])`, `clear`, `setMargin`,
  `setGoneMargin`, `centerHorizontally`, `centerVertically`,
  `setHorizontalBias`, `setVerticalBias`, `setGuidelineBegin/End/Percent`,
  `setVisibility`, `setWidth`, `setHeight`, `constrainWidth`,
  `constrainHeight`, `setDimensionRatio`, `setAlpha`, `size`, `contains`.
- Side constants match AndroidX: `LEFT=1, RIGHT=2, TOP=3, BOTTOM=4,
  START=5, END=6, BASELINE=7`; `PARENT_ID=0`; `UNSET=-1`.
- Note: `applyTo` overwrites every field from the set's constraint record,
  and a fresh `ConstraintSet` record defaults to `WRAP_CONTENT`, mirroring
  AndroidX. `ConstraintLayout.setConstraintSet` applies the set.

## Text input / IME

- `android.widget.TextView`: real buffer for `setText`, `append`,
  `selectAll`, `setSelection(int)`, `setSelection(int,int)`,
  `getSelectionStart/End`, `replaceTextRange`, `setHint/getHint`,
  `setInputType/getInputType`, `setImeOptions/getImeOptions`,
  `performEditorAction`, `onCheckIsTextEditor` (true for editable), and
  `onCreateInputConnection(EditorInfo)` which fills `inputType`, `imeOptions`,
  `actionId`, `hintText`, initial selection and package name and returns a
  `BaseInputConnection`. `onMeasure` override removed so `View.onMeasure`
  supplies `EXACTLY`/`AT_MOST` sizes (needed by RecyclerView/ConstraintLayout).
- `android.widget.EditText`: delegates inputType/hint/selection to
  `TextView`, marks itself editable, adds `(Context, AttributeSet[, int])`
  constructors.
- `android.text.InputType` added with standard `TYPE_CLASS_*`, `TYPE_TEXT_FLAG_*`,
  `TYPE_TEXT_VARIATION_*`, `TYPE_NUMBER_FLAG_*`, `TYPE_DATETIME_*` constants.
- `android.view.inputmethod.BaseInputConnection`: view- or Editable-backed
  connection implementing `commitText`, `setComposingText`,
  `setComposingRegion`, `finishComposingText`, `deleteSurroundingText`,
  `getTextBeforeCursor`, `getTextAfterCursor`, `getSelectedText`,
  `setSelection`, batch edits, `sendKeyEvent` (DEL, ENTER, digits, letters),
  `performEditorAction` (calls `TextView.performEditorAction`),
  `closeConnection`.
- `InputConnection` gained default methods for the above plus
  `commitCompletion`; `CompletionInfo` added.
- `EditorInfo` now has `initialSelStart`/`initialSelEnd` as `int`, plus
  `IME_ACTION_*`, `IME_FLAG_*`, `IME_MASK_ACTION`, extras.
- `InputMethodManager`: tracks `showSoftInput(view != null)` (returns true,
  sets active/shown view), `hideSoftInputFromWindow` (returns true only if
  shown), `isActive`, `isAcceptingText`, `restartInput`,
  `isSoftInputShown`, `getShownView`. Null-view calls preserve the old
  `false:false:false` behavior used by `tests/android_surface.rs`.
- `android.inputmethodservice.KeyboardView` + `Keyboard` minimal:
  `OnKeyboardActionListener` dispatch (`onPress/onRelease/onKey/onText/swipe*`),
  `setKeyboard/getKeyboard`, `setShifted/isShifted`, key/row model.

## Graphics

- `android.graphics.Path` stores sampled contours (moveTo/lineTo/quadTo/
  cubicTo and relative variants, close, rect/circle/oval/round-rect adds,
  addPath, arcTo via 32-entry unit-circle table, offset, transform(Matrix),
  computeBounds, isRect, isEmpty, fill type constants; `Direction`/`FillType`/
  `Op` expose the standard constant fields). `op` stays false.
- `android.graphics.Canvas`: implemented `drawPath` (fill via even-odd
  scanline + stroke via contour polyline), `drawBitmap` overloads
  (left/top, Rect→Rect, Rect→RectF, Matrix) through a transformed blit,
  `clipPath`, `clipOutRect`, `clipRect(Rect/RectF, Region.Op)`,
  `getClipBounds` (returns false on an empty `Canvas()`), `getMatrix`,
  `concat(Matrix)`, `saveLayerAlpha` (returns 0, preserves existing output).
  `clipPath`/`getClipBounds` return false without a backing bitmap to keep
  `tests/framework_expand11.rs` green.
- `android.graphics.BitmapFactory` replaced the generated no-op with a
  pure-Java decoder: PNG (8/16-bit and sub-byte, color types 0/2/3/4/6,
  PLTE/tRNS, all five filters, own DEFLATE/zlib inflater — no host hooks),
  BMP (24/32-bit uncompressed, top-down or bottom-up), `inJustDecodeBounds`,
  `inSampleSize`, `outWidth/outHeight/outMimeType`; `decodeByteArray`,
  `decodeStream`, `decodeResource`, `decodeResourceStream`, `decodeFile`,
  `decodeFileDescriptor` all wrap the same path.

## Tests

`tests/ui_framework_next.rs` runs `tests/fixtures/ui_framework_next.dex`
(source `tests/java_src/ui_framework_next/UiFrameworkNext.java`) against the
bundled stub dex and compares its stdout with the JVM run against
`framework/android_stubs.jar`. Coverage:

- IME: inputType/imeOptions/hint, setText/append/selectAll, EditorInfo fields,
  BaseInputConnection commit/delete/cursor/selection/key/editor-action,
  InputMethodManager show/hide/active.
- RecyclerView: LinearLayoutManager measure/layout, holder creation counts,
  click dispatch via `dispatchTouchEvent` (prints `click 1`), insert/remove/
  change notifications, scrollToPosition/smoothScrollToPosition, adapter swap,
  decorator count, ItemAnimator; GridLayoutManager span positions.
- ConstraintLayout: centering with bias, match-constraints child anchored to
  sibling, parent bottom/right anchors, ConstraintSet apply.
- Canvas/Path: fill/stroke, bounds, clip, bitmap blit.
- BitmapFactory: PNG + BMP pixels, inJustDecodeBounds, inSampleSize,
  decodeStream, invalid input.

Verified with:
`cargo test --test ui_framework_next --test android --test m4_services --test m7_corpus -j 1`
plus the existing framework fixture tests (`framework_expand8`,
`framework_expand11`, `render`) to confirm no regressions.
