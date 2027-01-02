package androidx.recyclerview.widget;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;

public class LinearLayoutManager extends RecyclerView.LayoutManager {
    public static final int HORIZONTAL = RecyclerView.HORIZONTAL;
    public static final int VERTICAL = RecyclerView.VERTICAL;

    protected int mOrientation = VERTICAL;
    protected boolean mReverseLayout;
    protected boolean mStackFromEnd;
    protected int mFirstVisiblePosition;
    protected int mLastVisiblePosition = RecyclerView.NO_POSITION;
    protected int mScrollOffset;
    protected int mPendingScrollPosition = RecyclerView.NO_POSITION;
    protected int mPendingScrollOffset;

    public LinearLayoutManager(Context context) {
        this(context, VERTICAL, false);
    }

    public LinearLayoutManager(Context context, int orientation, boolean reverseLayout) {
        setOrientation(orientation);
        setReverseLayout(reverseLayout);
    }

    public void setOrientation(int orientation) {
        if (orientation != HORIZONTAL && orientation != VERTICAL) {
            throw new IllegalArgumentException("invalid orientation:" + orientation);
        }
        mOrientation = orientation;
        requestLayout();
    }

    public int getOrientation() {
        return mOrientation;
    }

    public void setReverseLayout(boolean reverseLayout) {
        mReverseLayout = reverseLayout;
    }

    public boolean getReverseLayout() {
        return mReverseLayout;
    }

    public void setStackFromEnd(boolean stackFromEnd) {
        mStackFromEnd = stackFromEnd;
    }

    public boolean getStackFromEnd() {
        return mStackFromEnd;
    }

    @Override
    public boolean canScrollVertically() {
        return mOrientation == VERTICAL;
    }

    @Override
    public boolean canScrollHorizontally() {
        return mOrientation == HORIZONTAL;
    }

    @Override
    public void scrollToPosition(int position) {
        int count = getItemCount();
        if (position < 0) {
            position = 0;
        }
        if (count > 0 && position >= count) {
            position = count - 1;
        }
        mPendingScrollPosition = position;
        mPendingScrollOffset = 0;
    }

    @Override
    public void scrollToPositionWithOffset(int position, int offset) {
        int count = getItemCount();
        if (position < 0) {
            position = 0;
        }
        if (count > 0 && position >= count) {
            position = count - 1;
        }
        mPendingScrollPosition = position;
        mPendingScrollOffset = offset;
    }

    @Override
    public void smoothScrollToPosition(RecyclerView recyclerView,
            RecyclerView.State state, int position) {
        scrollToPosition(position);
        if (recyclerView != null) {
            recyclerView.setScrollStateInternal(RecyclerView.SCROLL_STATE_SETTLING);
        }
    }

    public int findFirstVisibleItemPosition() {
        return mFirstVisiblePosition;
    }

    public int findLastVisibleItemPosition() {
        return mLastVisiblePosition;
    }

    public int findFirstCompletelyVisibleItemPosition() {
        if (mScrollOffset != 0) {
            int count = getItemCount();
            int next = mFirstVisiblePosition + 1;
            return next < count ? next : RecyclerView.NO_POSITION;
        }
        return mFirstVisiblePosition;
    }

    public int findLastCompletelyVisibleItemPosition() {
        return mLastVisiblePosition;
    }

    public int computeVerticalScrollOffset() {
        return mFirstVisiblePosition;
    }

    public int computeVerticalScrollExtent() {
        int count = getItemCount();
        if (count == 0) {
            return 0;
        }
        return Math.max(1, mLastVisiblePosition - mFirstVisiblePosition + 1);
    }

    public int computeVerticalScrollRange() {
        return getItemCount();
    }

    public int computeHorizontalScrollOffset() {
        return mFirstVisiblePosition;
    }

    public int computeHorizontalScrollExtent() {
        return computeVerticalScrollExtent();
    }

    public int computeHorizontalScrollRange() {
        return getItemCount();
    }

    protected int itemExtent(RecyclerView.Recycler recycler, int position) {
        RecyclerView.ViewHolder holder = recycler.getHolderForPosition(position);
        if (holder != null && holder.itemView != null) {
            int size = mOrientation == VERTICAL
                    ? holder.itemView.getMeasuredHeight()
                    : holder.itemView.getMeasuredWidth();
            if (size > 0) {
                return size;
            }
        }
        return 48;
    }

    private void normalizeOffset(RecyclerView rv, RecyclerView.Recycler recycler, int count) {
        if (mFirstVisiblePosition < 0) {
            mFirstVisiblePosition = 0;
        }
        if (mFirstVisiblePosition >= count) {
            mFirstVisiblePosition = count - 1;
        }
        while (mScrollOffset > 0 && mFirstVisiblePosition < count) {
            int extent = itemExtent(recycler, mFirstVisiblePosition);
            if (mScrollOffset >= extent) {
                mScrollOffset -= extent;
                mFirstVisiblePosition++;
            } else {
                break;
            }
        }
        if (mFirstVisiblePosition >= count) {
            mFirstVisiblePosition = count - 1;
            mScrollOffset = 0;
        }
        while (mScrollOffset < 0 && mFirstVisiblePosition > 0) {
            mFirstVisiblePosition--;
            mScrollOffset += itemExtent(recycler, mFirstVisiblePosition);
        }
        if (mFirstVisiblePosition <= 0 && mScrollOffset < 0) {
            mScrollOffset = 0;
        }
    }

    @Override
    public void onLayoutChildren(RecyclerView.Recycler recycler, RecyclerView.State state) {
        RecyclerView rv = mRecyclerView;
        if (rv == null) {
            return;
        }
        int itemCount = getItemCount();
        if (itemCount == 0) {
            mFirstVisiblePosition = 0;
            mLastVisiblePosition = RecyclerView.NO_POSITION;
            mScrollOffset = 0;
            return;
        }
        if (mPendingScrollPosition != RecyclerView.NO_POSITION) {
            mFirstVisiblePosition = mPendingScrollPosition;
            mScrollOffset = mPendingScrollOffset;
            mPendingScrollPosition = RecyclerView.NO_POSITION;
            mPendingScrollOffset = 0;
        }
        normalizeOffset(rv, recycler, itemCount);
        boolean vertical = mOrientation == VERTICAL;
        int width = rv.getWidth() > 0 ? rv.getWidth() : rv.getMeasuredWidth();
        int height = rv.getHeight() > 0 ? rv.getHeight() : rv.getMeasuredHeight();
        int paddingLeft = rv.getPaddingLeft();
        int paddingTop = rv.getPaddingTop();
        int paddingRight = rv.getPaddingRight();
        int paddingBottom = rv.getPaddingBottom();
        int paddingH = paddingLeft + paddingRight;
        int paddingV = paddingTop + paddingBottom;
        int widthSpec = View.MeasureSpec.makeMeasureSpec(width, View.MeasureSpec.EXACTLY);
        int heightSpec = View.MeasureSpec.makeMeasureSpec(height, View.MeasureSpec.EXACTLY);
        int cursor = (vertical ? paddingTop : paddingLeft) - mScrollOffset;
        int crossStart = vertical ? paddingLeft : paddingTop;
        int crossEnd = vertical ? width - paddingRight : height - paddingBottom;
        int endLimit = vertical ? height - paddingBottom : width - paddingRight;
        int position = mFirstVisiblePosition;
        int laidOut = 0;
        int lastPosition = RecyclerView.NO_POSITION;
        while (position < itemCount) {
            View item = recycler.getViewForPosition(position);
            if (item == null) {
                break;
            }
            if (item.getParent() != rv) {
                rv.addView(item);
            }
            rv.measureItem(item, widthSpec, heightSpec, paddingH, paddingV);
            int itemWidth = item.getMeasuredWidth();
            int itemHeight = item.getMeasuredHeight();
            ViewGroup.LayoutParams lp = item.getLayoutParams();
            if (vertical) {
                if (itemHeight <= 0) {
                    itemHeight = 48;
                }
                int left = crossStart;
                int right = crossStart + itemWidth;
                if (itemWidth <= 0 || (lp != null
                        && lp.width == ViewGroup.LayoutParams.MATCH_PARENT)) {
                    right = crossEnd;
                }
                item.layout(left, cursor, right, cursor + itemHeight);
                cursor += itemHeight;
            } else {
                if (itemWidth <= 0) {
                    itemWidth = 48;
                }
                int top = crossStart;
                int bottom = crossStart + itemHeight;
                if (itemHeight <= 0 || (lp != null
                        && lp.height == ViewGroup.LayoutParams.MATCH_PARENT)) {
                    bottom = crossEnd;
                }
                item.layout(cursor, top, cursor + itemWidth, bottom);
                cursor += itemWidth;
            }
            lastPosition = position;
            position++;
            laidOut++;
            if (cursor >= endLimit) {
                break;
            }
        }
        mFirstVisiblePosition = mFirstVisiblePosition;
        mLastVisiblePosition = lastPosition;
        mScrollOffset = 0;
        if (laidOut == 0) {
            mLastVisiblePosition = mFirstVisiblePosition;
        }
    }

    @Override
    public int scrollVerticallyBy(int dy, RecyclerView.Recycler recycler,
            RecyclerView.State state) {
        if (mOrientation != VERTICAL) {
            return 0;
        }
        mScrollOffset += dy;
        return dy;
    }

    @Override
    public int scrollHorizontallyBy(int dx, RecyclerView.Recycler recycler,
            RecyclerView.State state) {
        if (mOrientation != HORIZONTAL) {
            return 0;
        }
        mScrollOffset += dx;
        return dx;
    }
}
