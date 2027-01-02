package androidx.recyclerview.widget;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;

public class GridLayoutManager extends LinearLayoutManager {
    public static abstract class SpanSizeLookup {
        private boolean mCacheSpanIndices;
        private int[] mSpanIndexCache = new int[0];

        public abstract int getSpanSize(int position);

        public void setSpanIndexCacheEnabled(boolean cacheSpanIndices) {
            mCacheSpanIndices = cacheSpanIndices;
            if (!cacheSpanIndices) {
                mSpanIndexCache = new int[0];
            }
        }

        public void invalidateSpanIndexCache() {
            mSpanIndexCache = new int[0];
        }

        public boolean isSpanIndexCacheEnabled() {
            return mCacheSpanIndices;
        }

        public int getSpanIndex(int position, int spanCount) {
            int positionSpanSize = getSpanSize(position);
            if (positionSpanSize == spanCount) {
                return 0;
            }
            int span = 0;
            int spanIndex = 0;
            for (int i = 0; i < position; i++) {
                int size = getSpanSize(i);
                span += size;
                if (span == spanCount) {
                    span = 0;
                    spanIndex = 0;
                } else if (span > spanCount) {
                    span = size;
                    spanIndex = 0;
                } else {
                    spanIndex += size;
                }
            }
            if (span + positionSpanSize <= spanCount) {
                return spanIndex;
            }
            return 0;
        }

        public int getSpanGroupIndex(int adapterPosition, int spanCount) {
            int span = 0;
            int groupIndex = 0;
            for (int i = 0; i < adapterPosition; i++) {
                int size = getSpanSize(i);
                span += size;
                if (span == spanCount) {
                    span = 0;
                    groupIndex++;
                } else if (span > spanCount) {
                    span = size;
                    groupIndex++;
                }
            }
            if (span + getSpanSize(adapterPosition) > spanCount) {
                groupIndex++;
            }
            return groupIndex;
        }
    }

    private static final class DefaultSpanSizeLookup extends SpanSizeLookup {
        @Override
        public int getSpanSize(int position) {
            return 1;
        }
    }

    private int mSpanCount;
    private SpanSizeLookup mSpanSizeLookup = new DefaultSpanSizeLookup();

    public GridLayoutManager(Context context, int spanCount) {
        super(context);
        setSpanCount(spanCount);
    }

    public GridLayoutManager(Context context, int spanCount, int orientation,
            boolean reverseLayout) {
        super(context, orientation, reverseLayout);
        setSpanCount(spanCount);
    }

    public void setSpanCount(int spanCount) {
        if (spanCount < 1) {
            throw new IllegalArgumentException("Span count should be at least 1. Provided " + spanCount);
        }
        mSpanCount = spanCount;
        requestLayout();
    }

    public int getSpanCount() {
        return mSpanCount;
    }

    public void setSpanSizeLookup(SpanSizeLookup spanSizeLookup) {
        mSpanSizeLookup = spanSizeLookup == null ? new DefaultSpanSizeLookup() : spanSizeLookup;
    }

    public SpanSizeLookup getSpanSizeLookup() {
        return mSpanSizeLookup;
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
        if (mFirstVisiblePosition < 0) {
            mFirstVisiblePosition = 0;
        }
        if (mFirstVisiblePosition >= itemCount) {
            mFirstVisiblePosition = itemCount - 1;
        }
        int spanCount = mSpanCount < 1 ? 1 : mSpanCount;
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
        int contentWidth = width - paddingH;
        int contentHeight = height - paddingV;
        int lineSize = vertical ? contentHeight : contentWidth;
        int cursor = (vertical ? paddingTop : paddingLeft) - mScrollOffset;
        int endLimit = (vertical ? height - paddingBottom : width - paddingRight);
        int position = mFirstVisiblePosition;
        int nextPosition = position;
        int lastPosition = RecyclerView.NO_POSITION;
        while (position < itemCount && cursor < endLimit) {
            int groupStart = position;
            int spanUsed = 0;
            int groupExtent = 0;
            while (position < itemCount) {
                int spanSize = mSpanSizeLookup.getSpanSize(position);
                if (spanSize < 1) {
                    spanSize = 1;
                }
                if (spanSize > spanCount) {
                    spanSize = spanCount;
                }
                if (spanUsed + spanSize > spanCount) {
                    break;
                }
                View item = recycler.getViewForPosition(position);
                if (item == null) {
                    break;
                }
                if (item.getParent() != rv) {
                    rv.addView(item);
                }
                rv.measureItem(item, widthSpec, heightSpec, paddingH, paddingV);
                spanUsed += spanSize;
                position++;
                lastPosition = position - 1;
                if (vertical) {
                    int itemHeight = item.getMeasuredHeight();
                    if (itemHeight <= 0) {
                        itemHeight = 48;
                    }
                    if (itemHeight > groupExtent) {
                        groupExtent = itemHeight;
                    }
                } else {
                    int itemWidth = item.getMeasuredWidth();
                    if (itemWidth <= 0) {
                        itemWidth = 48;
                    }
                    if (itemWidth > groupExtent) {
                        groupExtent = itemWidth;
                    }
                }
            }
            if (position == groupStart) {
                break;
            }
            if (groupExtent <= 0) {
                groupExtent = 48;
            }
            int spanIndex = 0;
            for (int i = groupStart; i < position; i++) {
                View item = recycler.getViewForPosition(i);
                if (item == null) {
                    continue;
                }
                int spanSize = mSpanSizeLookup.getSpanSize(i);
                if (spanSize < 1) {
                    spanSize = 1;
                }
                if (spanSize > spanCount) {
                    spanSize = spanCount;
                }
                if (vertical) {
                    int left = paddingLeft + (contentWidth * spanIndex) / spanCount;
                    int right = paddingLeft + (contentWidth * (spanIndex + spanSize)) / spanCount;
                    item.layout(left, cursor, right, cursor + groupExtent);
                } else {
                    int top = paddingTop + (contentHeight * spanIndex) / spanCount;
                    int bottom = paddingTop + (contentHeight * (spanIndex + spanSize)) / spanCount;
                    item.layout(cursor, top, cursor + groupExtent, bottom);
                }
                spanIndex += spanSize;
            }
            cursor += groupExtent;
            nextPosition = position;
        }
        mFirstVisiblePosition = mFirstVisiblePosition;
        mLastVisiblePosition = lastPosition;
        mScrollOffset = 0;
        if (lastPosition == RecyclerView.NO_POSITION) {
            mLastVisiblePosition = mFirstVisiblePosition;
        }
        if (nextPosition < mFirstVisiblePosition) {
            mFirstVisiblePosition = nextPosition;
        }
    }
}
