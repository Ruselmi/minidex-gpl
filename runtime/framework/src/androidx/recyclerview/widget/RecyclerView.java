package androidx.recyclerview.widget;

import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Rect;
import android.util.AttributeSet;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import java.util.ArrayList;

public class RecyclerView extends ViewGroup {
    public static final int HORIZONTAL = 0;
    public static final int VERTICAL = 1;
    public static final int NO_POSITION = -1;
    public static final int INVALID_TYPE = -1;
    public static final int SCROLL_STATE_IDLE = 0;
    public static final int SCROLL_STATE_DRAGGING = 1;
    public static final int SCROLL_STATE_SETTLING = 2;
    public static final int SCROLL_AXIS_NONE = 0;

    private Adapter mAdapter;
    private LayoutManager mLayoutManager;
    private ItemAnimator mItemAnimator;
    private final Recycler mRecycler = new Recycler(this);
    private final State mState = new State();
    private final ArrayList<OnScrollListener> mScrollListeners = new ArrayList<OnScrollListener>();
    private final ArrayList<OnItemTouchListener> mItemTouchListeners =
            new ArrayList<OnItemTouchListener>();
    private final ArrayList<ItemDecoration> mItemDecorations = new ArrayList<ItemDecoration>();
    private final RecyclerViewDataObserver mObserver = new RecyclerViewDataObserver();
    private boolean mHasFixedSize;
    private boolean mInLayout;
    private boolean mLayoutDirty = true;
    private int mScrollState = SCROLL_STATE_IDLE;
    private float mDownX;
    private float mDownY;
    private View mTouchTarget;
    private boolean mNestedScrollingEnabled = true;

    public RecyclerView(Context context) {
        super(context);
    }

    public RecyclerView(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public RecyclerView(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs, defStyleAttr);
    }

    public void setAdapter(Adapter adapter) {
        if (mAdapter != null) {
            mAdapter.unregisterAdapterDataObserver(mObserver);
            mAdapter.onDetachedFromRecyclerView(this);
        }
        mAdapter = adapter;
        mRecycler.clear();
        removeAllViews();
        if (adapter != null) {
            adapter.registerAdapterDataObserver(mObserver);
            adapter.onAttachedToRecyclerView(this);
        }
        mLayoutDirty = true;
        requestLayout();
        relayoutIfNeeded();
    }

    public void swapAdapter(Adapter adapter, boolean removeAndRecycleExistingViews) {
        setAdapter(adapter);
    }

    public Adapter getAdapter() {
        return mAdapter;
    }

    public void setLayoutManager(LayoutManager layout) {
        if (mLayoutManager == layout) {
            return;
        }
        if (mLayoutManager != null) {
            mLayoutManager.detachFromRecyclerView();
        }
        mLayoutManager = layout;
        if (layout != null) {
            layout.setRecyclerView(this);
        }
        mLayoutDirty = true;
        removeAllViews();
        requestLayout();
        relayoutIfNeeded();
    }

    public LayoutManager getLayoutManager() {
        return mLayoutManager;
    }

    public void setItemAnimator(ItemAnimator animator) {
        mItemAnimator = animator;
        if (mItemAnimator == null) {
            mItemAnimator = new DefaultItemAnimator();
        }
    }

    public ItemAnimator getItemAnimator() {
        if (mItemAnimator == null) {
            mItemAnimator = new DefaultItemAnimator();
        }
        return mItemAnimator;
    }

    public void setHasFixedSize(boolean hasFixedSize) {
        mHasFixedSize = hasFixedSize;
    }

    public boolean hasFixedSize() {
        return mHasFixedSize;
    }

    public boolean isComputingLayout() {
        return mInLayout;
    }

    public void setNestedScrollingEnabled(boolean enabled) {
        mNestedScrollingEnabled = enabled;
    }

    public boolean isNestedScrollingEnabled() {
        return mNestedScrollingEnabled;
    }

    public boolean isAttachedToWindow() {
        return getParent() != null;
    }

    public void addOnScrollListener(OnScrollListener listener) {
        if (listener != null && !mScrollListeners.contains(listener)) {
            mScrollListeners.add(listener);
        }
    }

    public void removeOnScrollListener(OnScrollListener listener) {
        if (listener != null) {
            mScrollListeners.remove(listener);
        }
    }

    public void clearOnScrollListeners() {
        mScrollListeners.clear();
    }

    public void addOnItemTouchListener(OnItemTouchListener listener) {
        if (listener != null && !mItemTouchListeners.contains(listener)) {
            mItemTouchListeners.add(listener);
        }
    }

    public void removeOnItemTouchListener(OnItemTouchListener listener) {
        if (listener != null) {
            mItemTouchListeners.remove(listener);
        }
    }

    public void addItemDecoration(ItemDecoration decor) {
        addItemDecoration(decor, -1);
    }

    public void addItemDecoration(ItemDecoration decor, int index) {
        if (decor == null) {
            return;
        }
        if (index < 0 || index > mItemDecorations.size()) {
            mItemDecorations.add(decor);
        } else {
            mItemDecorations.add(index, decor);
        }
        requestLayout();
    }

    public void removeItemDecoration(ItemDecoration decor) {
        if (decor != null) {
            mItemDecorations.remove(decor);
            requestLayout();
        }
    }

    public void removeItemDecorationAt(int index) {
        if (index >= 0 && index < mItemDecorations.size()) {
            mItemDecorations.remove(index);
            requestLayout();
        }
    }

    public ItemDecoration getItemDecorationAt(int index) {
        if (index < 0 || index >= mItemDecorations.size()) {
            return null;
        }
        return mItemDecorations.get(index);
    }

    public int getItemDecorationCount() {
        return mItemDecorations.size();
    }

    public void invalidateItemDecorations() {
        requestLayout();
    }

    public Recycler getRecycledViewPool() {
        return mRecycler;
    }

    public int getScrollState() {
        return mScrollState;
    }

    private void setScrollState(int state) {
        if (mScrollState == state) {
            return;
        }
        mScrollState = state;
        for (int i = 0; i < mScrollListeners.size(); i++) {
            mScrollListeners.get(i).onScrollStateChanged(this, state);
        }
    }

    public void scrollToPosition(int position) {
        if (mLayoutManager != null) {
            mLayoutManager.scrollToPosition(position);
            relayoutIfNeeded();
        }
    }

    public void smoothScrollToPosition(int position) {
        if (mLayoutManager != null) {
            mLayoutManager.smoothScrollToPosition(this, mState, position);
            relayoutIfNeeded();
        }
    }

    public void scrollToPositionWithOffset(int position, int offset) {
        if (mLayoutManager != null) {
            mLayoutManager.scrollToPositionWithOffset(position, offset);
            relayoutIfNeeded();
        }
    }

    public void scrollBy(int x, int y) {
        if (mLayoutManager == null) {
            return;
        }
        int consumedX = 0;
        int consumedY = 0;
        if (mLayoutManager.canScrollHorizontally()) {
            consumedX = mLayoutManager.scrollHorizontallyBy(x, mRecycler, mState);
        }
        if (mLayoutManager.canScrollVertically()) {
            consumedY = mLayoutManager.scrollVerticallyBy(y, mRecycler, mState);
        }
        if (consumedX != 0 || consumedY != 0) {
            relayoutIfNeeded();
            for (int i = 0; i < mScrollListeners.size(); i++) {
                mScrollListeners.get(i).onScrolled(this, consumedX, consumedY);
            }
        }
    }

    public void stopScroll() {
        setScrollState(SCROLL_STATE_IDLE);
    }

    public View findChildViewUnder(float x, float y) {
        for (int i = getChildCount() - 1; i >= 0; i--) {
            View child = getChildAt(i);
            if (child == null) {
                continue;
            }
            if (x >= child.getLeft() && x <= child.getRight()
                    && y >= child.getTop() && y <= child.getBottom()) {
                return child;
            }
        }
        return null;
    }

    public ViewHolder getChildViewHolder(View child) {
        if (child == null) {
            return null;
        }
        return mRecycler.getHolderForView(child);
    }

    public int getChildAdapterPosition(View child) {
        ViewHolder holder = getChildViewHolder(child);
        return holder == null ? NO_POSITION : holder.getAdapterPosition();
    }

    public int getChildLayoutPosition(View child) {
        return getChildAdapterPosition(child);
    }

    public ViewHolder findContainingViewHolder(View view) {
        View current = view;
        while (current != null && current != this) {
            ViewHolder holder = mRecycler.getHolderForView(current);
            if (holder != null) {
                return holder;
            }
            android.view.ViewParent parent = current.getParent();
            if (parent instanceof View) {
                current = (View) parent;
            } else {
                current = null;
            }
        }
        return null;
    }

    public ViewHolder findViewHolderForAdapterPosition(int position) {
        return mRecycler.getHolderForPosition(position);
    }

    public ViewHolder findViewHolderForLayoutPosition(int position) {
        return mRecycler.getHolderForPosition(position);
    }

    public ViewHolder findViewHolderForItemId(long id) {
        if (mAdapter == null || !mAdapter.hasStableIds()) {
            return null;
        }
        int count = mAdapter.getItemCount();
        for (int i = 0; i < count; i++) {
            if (mAdapter.getItemId(i) == id) {
                return mRecycler.getHolderForPosition(i);
            }
        }
        return null;
    }

    public int getAdapterItemCount() {
        return mAdapter == null ? 0 : mAdapter.getItemCount();
    }

    public ViewHolder createAndBindViewHolder(int position) {
        if (mAdapter == null || position < 0 || position >= mAdapter.getItemCount()) {
            return null;
        }
        int viewType = mAdapter.getItemViewType(position);
        Adapter raw = mAdapter;
        ViewHolder holder = (ViewHolder) raw.createViewHolder(this, viewType);
        if (holder == null || holder.itemView == null) {
            return null;
        }
        holder.mOwnerRecyclerView = this;
        holder.mPosition = position;
        holder.mItemViewType = viewType;
        raw.bindViewHolder(holder, position);
        return holder;
    }

    private void relayoutIfNeeded() {
        if (mInLayout) {
            return;
        }
        if (getWidth() > 0 && getHeight() > 0) {
            layout(getLeft(), getTop(), getRight(), getBottom());
        }
    }

    @Override
    public void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        if (mLayoutManager == null || mAdapter == null || mAdapter.getItemCount() == 0) {
            super.onMeasure(widthMeasureSpec, heightMeasureSpec);
            return;
        }
        int widthMode = MeasureSpec.getMode(widthMeasureSpec);
        int widthSize = MeasureSpec.getSize(widthMeasureSpec);
        int heightMode = MeasureSpec.getMode(heightMeasureSpec);
        int heightSize = MeasureSpec.getSize(heightMeasureSpec);
        int paddingH = getPaddingLeft() + getPaddingRight();
        int paddingV = getPaddingTop() + getPaddingBottom();
        int count = mAdapter.getItemCount();
        boolean vertical = mLayoutManager.prefersVertical();

        View first = null;
        ViewHolder firstHolder = mRecycler.getHolderForPosition(0);
        if (firstHolder == null) {
            firstHolder = createAndBindViewHolder(0);
            if (firstHolder != null) {
                mRecycler.add(firstHolder, 0);
            }
        }
        if (firstHolder != null) {
            first = firstHolder.itemView;
            measureItem(first, widthMeasureSpec, heightMeasureSpec, paddingH, paddingV);
        }
        int itemW = first == null ? 0 : first.getMeasuredWidth();
        int itemH = first == null ? 0 : first.getMeasuredHeight();
        if (itemW <= 0) {
            itemW = vertical ? widthSize - paddingH : 0;
        }
        if (itemH <= 0) {
            itemH = vertical ? 48 : heightSize - paddingV;
        }
        if (itemH <= 0) {
            itemH = 48;
        }
        int contentW;
        int contentH;
        if (vertical) {
            contentW = itemW + paddingH;
            contentH = itemH * count + paddingV;
        } else {
            contentW = itemW * count + paddingH;
            contentH = itemH + paddingV;
        }
        int resolvedW;
        if (widthMode == MeasureSpec.EXACTLY) {
            resolvedW = widthSize;
        } else if (widthMode == MeasureSpec.AT_MOST) {
            resolvedW = contentW < widthSize ? contentW : widthSize;
        } else {
            resolvedW = contentW;
        }
        int resolvedH;
        if (heightMode == MeasureSpec.EXACTLY) {
            resolvedH = heightSize;
        } else if (heightMode == MeasureSpec.AT_MOST) {
            resolvedH = contentH < heightSize ? contentH : heightSize;
        } else {
            resolvedH = contentH;
        }
        setMeasuredDimension(resolvedW, resolvedH);
    }

    public void measureItem(View child, int parentWidthSpec, int parentHeightSpec,
            int paddingH, int paddingV) {
        if (child == null) {
            return;
        }
        ViewGroup.LayoutParams lp = child.getLayoutParams();
        int lpW = lp == null ? ViewGroup.LayoutParams.WRAP_CONTENT : lp.width;
        int lpH = lp == null ? ViewGroup.LayoutParams.WRAP_CONTENT : lp.height;
        int childWidthSpec = getChildMeasureSpec(parentWidthSpec, paddingH, lpW);
        int childHeightSpec = getChildMeasureSpec(parentHeightSpec, paddingV, lpH);
        child.measure(childWidthSpec, childHeightSpec);
    }

    @Override
    public void onLayout(boolean changed, int l, int t, int r, int b) {
        if (mLayoutManager == null) {
            return;
        }
        mInLayout = true;
        removeAllViews();
        mLayoutManager.onLayoutChildren(mRecycler, mState);
        mLayoutDirty = false;
        mInLayout = false;
    }

    @Override
    public ViewGroup.LayoutParams generateDefaultLayoutParams() {
        return new LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                ViewGroup.LayoutParams.WRAP_CONTENT);
    }

    @Override
    public ViewGroup.LayoutParams generateLayoutParams(AttributeSet attrs) {
        return new LayoutParams(getContext(), attrs);
    }

    @Override
    public ViewGroup.LayoutParams generateLayoutParams(ViewGroup.LayoutParams p) {
        if (p instanceof MarginLayoutParams) {
            return new LayoutParams((MarginLayoutParams) p);
        }
        return new LayoutParams(p);
    }

    @Override
    protected boolean checkLayoutParams(ViewGroup.LayoutParams p) {
        return p instanceof LayoutParams;
    }

    @Override
    public boolean dispatchTouchEvent(MotionEvent event) {
        if (event == null) {
            return false;
        }
        for (int i = 0; i < mItemTouchListeners.size(); i++) {
            mItemTouchListeners.get(i).onInterceptTouchEvent(this, event);
        }
        boolean handled = onTouchEvent(event);
        boolean superHandled = super.dispatchTouchEvent(event);
        return handled || superHandled;
    }

    @Override
    public boolean onTouchEvent(MotionEvent event) {
        if (event == null) {
            return false;
        }
        for (int i = 0; i < mItemTouchListeners.size(); i++) {
            mItemTouchListeners.get(i).onTouchEvent(this, event);
        }
        int action = event.getAction();
        if (action == 0) {
            mDownX = event.getX();
            mDownY = event.getY();
            mTouchTarget = findChildViewUnder(mDownX, mDownY);
            return mTouchTarget != null;
        }
        if (action == 1) {
            View target = findChildViewUnder(event.getX(), event.getY());
            if (target != null && target == mTouchTarget) {
                if (target.performClick()) {
                    return true;
                }
                ViewHolder holder = getChildViewHolder(target);
                if (holder != null && holder.itemView != target) {
                    return holder.itemView.performClick();
                }
            }
            mTouchTarget = null;
            return false;
        }
        if (action == 3) {
            mTouchTarget = null;
        }
        return false;
    }

    public void dispatchOnScrolled(int dx, int dy) {
        for (int i = 0; i < mScrollListeners.size(); i++) {
            mScrollListeners.get(i).onScrolled(this, dx, dy);
        }
    }

    public void setScrollStateInternal(int state) {
        setScrollState(state);
    }

    public boolean startScrollIfNeeded() {
        setScrollState(SCROLL_STATE_DRAGGING);
        return true;
    }

    public void onScrolled(int dx, int dy) {
        for (int i = 0; i < mScrollListeners.size(); i++) {
            mScrollListeners.get(i).onScrolled(this, dx, dy);
        }
    }

    private final class RecyclerViewDataObserver extends AdapterDataObserver {
        @Override
        public void onChanged() {
            mRecycler.clear();
            mLayoutDirty = true;
            requestLayout();
            relayoutIfNeeded();
        }

        @Override
        public void onItemRangeChanged(int positionStart, int itemCount) {
            mLayoutDirty = true;
            requestLayout();
            relayoutIfNeeded();
        }

        @Override
        public void onItemRangeInserted(int positionStart, int itemCount) {
            mLayoutDirty = true;
            requestLayout();
            relayoutIfNeeded();
        }

        @Override
        public void onItemRangeRemoved(int positionStart, int itemCount) {
            mRecycler.removeFrom(positionStart, itemCount);
            mLayoutDirty = true;
            requestLayout();
            relayoutIfNeeded();
        }

        @Override
        public void onItemRangeMoved(int fromPosition, int toPosition, int itemCount) {
            mLayoutDirty = true;
            requestLayout();
            relayoutIfNeeded();
        }
    }

    public static class LayoutParams extends ViewGroup.MarginLayoutParams {
        public LayoutParams(Context c, AttributeSet attrs) {
            super(c, attrs);
        }

        public LayoutParams(int width, int height) {
            super(width, height);
        }

        public LayoutParams(ViewGroup.MarginLayoutParams source) {
            super(source);
        }

        public LayoutParams(ViewGroup.LayoutParams source) {
            super(source);
        }

        public LayoutParams(LayoutParams source) {
            super(source);
        }
    }

    public static abstract class ViewHolder {
        public final View itemView;
        int mPosition = NO_POSITION;
        int mOldPosition = NO_POSITION;
        int mItemViewType = INVALID_TYPE;
        long mItemId = NO_POSITION;
        boolean mRecyclable = true;
        RecyclerView mOwnerRecyclerView;

        public ViewHolder(View itemView) {
            if (itemView == null) {
                throw new IllegalArgumentException("itemView may not be null");
            }
            this.itemView = itemView;
        }

        public final int getAdapterPosition() {
            if (mOwnerRecyclerView == null) {
                return NO_POSITION;
            }
            return mPosition;
        }

        public final int getLayoutPosition() {
            return mPosition;
        }

        public final int getBindingAdapterPosition() {
            return mPosition;
        }

        public final int getAbsoluteAdapterPosition() {
            return mPosition;
        }

        public final int getOldPosition() {
            return mOldPosition;
        }

        public final int getItemViewType() {
            return mItemViewType;
        }

        public final int getPosition() {
            return mPosition;
        }

        public final long getItemId() {
            return mItemId;
        }

        public final void setIsRecyclable(boolean recyclable) {
            this.mRecyclable = recyclable;
        }

        public final boolean isRecyclable() {
            return mRecyclable;
        }

        public final boolean isBound() {
            return mPosition != NO_POSITION;
        }

        void setPosition(int position) {
            this.mPosition = position;
        }
    }

    public static abstract class AdapterDataObserver {
        public void onChanged() {}

        public void onItemRangeChanged(int positionStart, int itemCount) {}

        public void onItemRangeChanged(int positionStart, int itemCount, Object payload) {
            onItemRangeChanged(positionStart, itemCount);
        }

        public void onItemRangeInserted(int positionStart, int itemCount) {}

        public void onItemRangeRemoved(int positionStart, int itemCount) {}

        public void onItemRangeMoved(int fromPosition, int toPosition, int itemCount) {}

        public void onStateRestorationPolicyChanged() {}
    }

    public static class AdapterDataObservable {
        private final ArrayList<AdapterDataObserver> observers = new ArrayList<AdapterDataObserver>();

        public void registerObserver(AdapterDataObserver observer) {
            if (observer != null && !observers.contains(observer)) {
                observers.add(observer);
            }
        }

        public void unregisterObserver(AdapterDataObserver observer) {
            if (observer != null) {
                observers.remove(observer);
            }
        }

        public boolean hasObservers() {
            return observers.size() > 0;
        }

        public void notifyChanged() {
            for (int i = observers.size() - 1; i >= 0; i--) {
                observers.get(i).onChanged();
            }
        }

        public void notifyItemRangeChanged(int positionStart, int itemCount, Object payload) {
            for (int i = observers.size() - 1; i >= 0; i--) {
                observers.get(i).onItemRangeChanged(positionStart, itemCount, payload);
            }
        }

        public void notifyItemRangeInserted(int positionStart, int itemCount) {
            for (int i = observers.size() - 1; i >= 0; i--) {
                observers.get(i).onItemRangeInserted(positionStart, itemCount);
            }
        }

        public void notifyItemRangeRemoved(int positionStart, int itemCount) {
            for (int i = observers.size() - 1; i >= 0; i--) {
                observers.get(i).onItemRangeRemoved(positionStart, itemCount);
            }
        }

        public void notifyItemMoved(int fromPosition, int toPosition) {
            for (int i = observers.size() - 1; i >= 0; i--) {
                observers.get(i).onItemRangeMoved(fromPosition, toPosition, 1);
            }
        }
    }

    public static abstract class Adapter<VH extends ViewHolder> {
        private final AdapterDataObservable mObservable = new AdapterDataObservable();
        private boolean mHasStableIds;

        public abstract VH onCreateViewHolder(ViewGroup parent, int viewType);

        public abstract void onBindViewHolder(VH holder, int position);

        public void onBindViewHolder(VH holder, int position, java.util.List<Object> payloads) {
            onBindViewHolder(holder, position);
        }

        public abstract int getItemCount();

        public int getItemViewType(int position) {
            return 0;
        }

        public long getItemId(int position) {
            return NO_POSITION;
        }

        public final boolean hasStableIds() {
            return mHasStableIds;
        }

        public void setHasStableIds(boolean hasStableIds) {
            if (mObservable.hasObservers()) {
                mObservable.notifyChanged();
            }
            mHasStableIds = hasStableIds;
        }

        public final VH createViewHolder(ViewGroup parent, int viewType) {
            VH holder = onCreateViewHolder(parent, viewType);
            if (holder != null) {
                holder.mItemViewType = viewType;
                if (parent instanceof RecyclerView) {
                    holder.mOwnerRecyclerView = (RecyclerView) parent;
                }
            }
            return holder;
        }

        public final void bindViewHolder(VH holder, int position) {
            if (holder == null) {
                return;
            }
            holder.mPosition = position;
            if (mHasStableIds) {
                holder.mItemId = getItemId(position);
            }
            onBindViewHolder(holder, position);
        }

        public void onViewAttachedToWindow(VH holder) {}

        public void onViewDetachedFromWindow(VH holder) {}

        public void onAttachedToRecyclerView(RecyclerView recyclerView) {}

        public void onDetachedFromRecyclerView(RecyclerView recyclerView) {}

        public void registerAdapterDataObserver(AdapterDataObserver observer) {
            mObservable.registerObserver(observer);
        }

        public void unregisterAdapterDataObserver(AdapterDataObserver observer) {
            mObservable.unregisterObserver(observer);
        }

        public final boolean hasObservers() {
            return mObservable.hasObservers();
        }

        public void notifyDataSetChanged() {
            mObservable.notifyChanged();
        }

        public final void notifyItemChanged(int position) {
            mObservable.notifyItemRangeChanged(position, 1, null);
        }

        public final void notifyItemChanged(int position, Object payload) {
            mObservable.notifyItemRangeChanged(position, 1, payload);
        }

        public final void notifyItemRangeChanged(int positionStart, int itemCount) {
            mObservable.notifyItemRangeChanged(positionStart, itemCount, null);
        }

        public final void notifyItemRangeChanged(int positionStart, int itemCount, Object payload) {
            mObservable.notifyItemRangeChanged(positionStart, itemCount, payload);
        }

        public final void notifyItemInserted(int position) {
            mObservable.notifyItemRangeInserted(position, 1);
        }

        public final void notifyItemMoved(int fromPosition, int toPosition) {
            mObservable.notifyItemMoved(fromPosition, toPosition);
        }

        public final void notifyItemRangeInserted(int positionStart, int itemCount) {
            mObservable.notifyItemRangeInserted(positionStart, itemCount);
        }

        public final void notifyItemRemoved(int position) {
            mObservable.notifyItemRangeRemoved(position, 1);
        }

        public final void notifyItemRangeRemoved(int positionStart, int itemCount) {
            mObservable.notifyItemRangeRemoved(positionStart, itemCount);
        }
    }

    public static class Recycler {
        private final RecyclerView mRecyclerView;
        private int[] mPositions = new int[16];
        private ViewHolder[] mHolders = new ViewHolder[16];
        private int mSize;

        Recycler(RecyclerView recyclerView) {
            this.mRecyclerView = recyclerView;
        }

        private int indexOf(int position) {
            for (int i = 0; i < mSize; i++) {
                if (mPositions[i] == position) {
                    return i;
                }
            }
            return -1;
        }

        public void add(ViewHolder holder, int position) {
            int existing = indexOf(position);
            if (existing >= 0) {
                mHolders[existing] = holder;
                return;
            }
            if (mSize == mPositions.length) {
                int[] nextPositions = new int[mSize * 2];
                ViewHolder[] nextHolders = new ViewHolder[mSize * 2];
                for (int i = 0; i < mSize; i++) {
                    nextPositions[i] = mPositions[i];
                    nextHolders[i] = mHolders[i];
                }
                mPositions = nextPositions;
                mHolders = nextHolders;
            }
            mPositions[mSize] = position;
            mHolders[mSize] = holder;
            mSize++;
        }

        public View getViewForPosition(int position) {
            ViewHolder holder = getHolderForPosition(position);
            if (holder == null) {
                holder = mRecyclerView.createAndBindViewHolder(position);
                if (holder != null) {
                    add(holder, position);
                }
            }
            if (holder == null) {
                return null;
            }
            return holder.itemView;
        }

        public ViewHolder getHolderForPosition(int position) {
            int idx = indexOf(position);
            if (idx < 0) {
                return null;
            }
            return mHolders[idx];
        }

        public ViewHolder getHolderForView(View view) {
            if (view == null) {
                return null;
            }
            for (int i = 0; i < mSize; i++) {
                ViewHolder holder = mHolders[i];
                if (holder != null && holder.itemView == view) {
                    return holder;
                }
            }
            return null;
        }

        public void removeFrom(int positionStart, int itemCount) {
            int w = 0;
            for (int i = 0; i < mSize; i++) {
                int pos = mPositions[i];
                if (pos < positionStart || pos >= positionStart + itemCount) {
                    int newPos = pos >= positionStart + itemCount ? pos - itemCount : pos;
                    mPositions[w] = newPos;
                    mHolders[w] = mHolders[i];
                    w++;
                }
            }
            for (int i = w; i < mSize; i++) {
                mHolders[i] = null;
            }
            mSize = w;
        }

        public void clear() {
            for (int i = 0; i < mSize; i++) {
                mHolders[i] = null;
            }
            mSize = 0;
        }

        public int getScrapCount() {
            return mSize;
        }

        public View getScrapViewAt(int index) {
            if (index < 0 || index >= mSize) {
                return null;
            }
            return mHolders[index] == null ? null : mHolders[index].itemView;
        }

        public void recycleView(View view) {}
    }

    public static class State {
        private int mTargetPosition = NO_POSITION;

        public State() {}

        public int getTargetScrollPosition() {
            return mTargetPosition;
        }

        public boolean hasTargetScrollPosition() {
            return mTargetPosition != NO_POSITION;
        }

        public boolean didStructureChange() {
            return false;
        }

        public int getItemCount() {
            return 0;
        }
    }

    public static abstract class LayoutManager {
        RecyclerView mRecyclerView;

        void setRecyclerView(RecyclerView recyclerView) {
            this.mRecyclerView = recyclerView;
        }

        void detachFromRecyclerView() {
            this.mRecyclerView = null;
        }

        public RecyclerView getRecyclerView() {
            return mRecyclerView;
        }

        public abstract void onLayoutChildren(Recycler recycler, State state);

        public void onMeasure(Recycler recycler, State state, int widthSpec, int heightSpec) {}

        public boolean canScrollHorizontally() {
            return false;
        }

        public boolean canScrollVertically() {
            return false;
        }

        boolean prefersVertical() {
            if (canScrollVertically() && !canScrollHorizontally()) {
                return true;
            }
            if (canScrollHorizontally() && !canScrollVertically()) {
                return false;
            }
            return true;
        }

        public int scrollHorizontallyBy(int dx, Recycler recycler, State state) {
            return 0;
        }

        public int scrollVerticallyBy(int dy, Recycler recycler, State state) {
            return 0;
        }

        public void scrollToPosition(int position) {}

        public void smoothScrollToPosition(RecyclerView recyclerView, State state, int position) {
            scrollToPosition(position);
        }

        public void scrollToPositionWithOffset(int position, int offset) {
            scrollToPosition(position);
        }

        public void startSmoothScroll(SmoothScroller smoothScroller) {}

        public boolean isSmoothScrolling() {
            return false;
        }

        public int getChildCount() {
            return mRecyclerView == null ? 0 : mRecyclerView.getChildCount();
        }

        public View getChildAt(int index) {
            return mRecyclerView == null ? null : mRecyclerView.getChildAt(index);
        }

        public void removeAllViews() {
            if (mRecyclerView != null) {
                mRecyclerView.removeAllViews();
            }
        }

        public void detachAndScrapAttachedViews(Recycler recycler) {
            removeAllViews();
        }

        public View getPositionView(int position) {
            if (mRecyclerView == null) {
                return null;
            }
            for (int i = 0; i < mRecyclerView.getChildCount(); i++) {
                View child = mRecyclerView.getChildAt(i);
                if (mRecyclerView.getChildAdapterPosition(child) == position) {
                    return child;
                }
            }
            return null;
        }

        public View findViewByPosition(int position) {
            ViewHolder holder = mRecyclerView == null ? null
                    : mRecyclerView.findViewHolderForAdapterPosition(position);
            return holder == null ? null : holder.itemView;
        }

        public int getPosition(View view) {
            if (mRecyclerView == null || view == null) {
                return NO_POSITION;
            }
            return mRecyclerView.getChildAdapterPosition(view);
        }

        public int getItemCount() {
            RecyclerView rv = mRecyclerView;
            if (rv == null || rv.getAdapter() == null) {
                return 0;
            }
            return rv.getAdapter().getItemCount();
        }

        public int getPaddingLeft() {
            return mRecyclerView == null ? 0 : mRecyclerView.getPaddingLeft();
        }

        public int getPaddingTop() {
            return mRecyclerView == null ? 0 : mRecyclerView.getPaddingTop();
        }

        public int getPaddingRight() {
            return mRecyclerView == null ? 0 : mRecyclerView.getPaddingRight();
        }

        public int getPaddingBottom() {
            return mRecyclerView == null ? 0 : mRecyclerView.getPaddingBottom();
        }

        public int getWidth() {
            if (mRecyclerView == null) {
                return 0;
            }
            return mRecyclerView.getWidth() > 0
                    ? mRecyclerView.getWidth() : mRecyclerView.getMeasuredWidth();
        }

        public int getHeight() {
            if (mRecyclerView == null) {
                return 0;
            }
            return mRecyclerView.getHeight() > 0
                    ? mRecyclerView.getHeight() : mRecyclerView.getMeasuredHeight();
        }

        public void requestLayout() {
            if (mRecyclerView != null) {
                mRecyclerView.requestLayout();
            }
        }

        public void assertNotInLayoutOrScroll(String message) {}

        public boolean isAutoMeasureEnabled() {
            return true;
        }

        public void setAutoMeasureEnabled(boolean enabled) {}

        public void onDetachedFromWindow(RecyclerView view, Recycler recycler) {}

        public void onAdapterChanged(Adapter oldAdapter, Adapter newAdapter) {}

        public LayoutParams generateDefaultLayoutParams() {
            return new LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                    ViewGroup.LayoutParams.WRAP_CONTENT);
        }

        public boolean checkLayoutParams(LayoutParams lp) {
            return lp != null;
        }
    }

    public static abstract class SmoothScroller {
        public void start(RecyclerView recyclerView, LayoutManager layoutManager) {}

        public void stop() {}

        public boolean isRunning() {
            return false;
        }
    }

    public static abstract class ItemDecoration {
        public void onDraw(Canvas c, RecyclerView parent, State state) {}

        public void onDrawOver(Canvas c, RecyclerView parent, State state) {}

        public void getItemOffsets(Rect outRect, View view, RecyclerView parent, State state) {}
    }

    public static abstract class ItemAnimator {
        public static final int FLAG_CHANGED = 2;
        public static final int FLAG_REMOVED = 8;
        public static final int FLAG_INVALIDATED = 64;
        public static final int FLAG_MOVED = 2048;

        public static class ItemHolderInfo {
            public int left;
            public int top;
            public int right;
            public int bottom;
            public int changeFlags;

            public ItemHolderInfo() {}

            public ItemHolderInfo setFrom(ViewHolder holder) {
                View view = holder == null ? null : holder.itemView;
                if (view != null) {
                    left = view.getLeft();
                    top = view.getTop();
                    right = view.getRight();
                    bottom = view.getBottom();
                }
                return this;
            }
        }

        public interface ItemAnimatorFinishedListener {
            void onAnimationsFinished();
        }

        public interface ItemAnimatorListener {
            void onAnimationFinished(ViewHolder item);
        }

        private long addDuration = 120L;
        private long removeDuration = 120L;
        private long moveDuration = 250L;
        private long changeDuration = 250L;
        private boolean supportsChangeAnimations = true;

        public boolean animateDisappearance(ViewHolder viewHolder,
                ItemHolderInfo preLayoutInfo, ItemHolderInfo postLayoutInfo) {
            return false;
        }

        public boolean animateAppearance(ViewHolder viewHolder,
                ItemHolderInfo preLayoutInfo, ItemHolderInfo postLayoutInfo) {
            return false;
        }

        public boolean animatePersistence(ViewHolder viewHolder,
                ItemHolderInfo preInfo, ItemHolderInfo postInfo) {
            return false;
        }

        public boolean animateChange(ViewHolder oldHolder, ViewHolder newHolder,
                ItemHolderInfo preLayoutInfo, ItemHolderInfo postLayoutInfo) {
            return false;
        }

        public abstract void runPendingAnimations();

        public abstract void endAnimation(ViewHolder item);

        public abstract void endAnimations();

        public abstract boolean isRunning();

        public boolean isRunning(ItemAnimatorFinishedListener listener) {
            if (listener != null) {
                listener.onAnimationsFinished();
            }
            return false;
        }

        public long getAddDuration() {
            return addDuration;
        }

        public void setAddDuration(long addDuration) {
            this.addDuration = addDuration;
        }

        public long getRemoveDuration() {
            return removeDuration;
        }

        public void setRemoveDuration(long removeDuration) {
            this.removeDuration = removeDuration;
        }

        public long getMoveDuration() {
            return moveDuration;
        }

        public void setMoveDuration(long moveDuration) {
            this.moveDuration = moveDuration;
        }

        public long getChangeDuration() {
            return changeDuration;
        }

        public void setChangeDuration(long changeDuration) {
            this.changeDuration = changeDuration;
        }

        public boolean canReuseUpdatedViewHolder(ViewHolder viewHolder) {
            return true;
        }

        public boolean supportsChangeAnimations() {
            return supportsChangeAnimations;
        }

        public void setSupportsChangeAnimations(boolean supportsChangeAnimations) {
            this.supportsChangeAnimations = supportsChangeAnimations;
        }

        public void setListener(ItemAnimatorListener listener) {}
    }

    public static abstract class OnScrollListener {
        public void onScrollStateChanged(RecyclerView recyclerView, int newState) {}

        public void onScrolled(RecyclerView recyclerView, int dx, int dy) {}
    }

    public interface OnItemTouchListener {
        boolean onInterceptTouchEvent(RecyclerView rv, MotionEvent e);

        void onTouchEvent(RecyclerView rv, MotionEvent e);

        void onRequestDisallowInterceptTouchEvent(boolean disallowIntercept);
    }

    public interface OnChildAttachStateChangeListener {
        void onChildViewAttachedToWindow(View view);

        void onChildViewDetachedFromWindow(View view);
    }

    public static class SimpleOnItemTouchListener implements OnItemTouchListener {
        public SimpleOnItemTouchListener() {}

        @Override
        public boolean onInterceptTouchEvent(RecyclerView rv, MotionEvent e) {
            return false;
        }

        @Override
        public void onTouchEvent(RecyclerView rv, MotionEvent e) {}

        @Override
        public void onRequestDisallowInterceptTouchEvent(boolean disallowIntercept) {}
    }
}
