package androidx.constraintlayout.widget;

import android.content.Context;
import android.util.AttributeSet;
import android.view.View;
import android.view.ViewGroup;

public class ConstraintLayout extends ViewGroup {
    public static final int PARENT_ID = 0;

    private static final int SIDE_LEFT = 1;
    private static final int SIDE_RIGHT = 2;
    private static final int SIDE_TOP = 3;
    private static final int SIDE_BOTTOM = 4;

    private ConstraintSet mConstraintSet;

    private int[] mIds = new int[0];
    private int[] mCurLeft = new int[0];
    private int[] mCurRight = new int[0];
    private int[] mCurTop = new int[0];
    private int[] mCurBottom = new int[0];
    private int[] mPrevLeft = new int[0];
    private int[] mPrevRight = new int[0];
    private int[] mPrevTop = new int[0];
    private int[] mPrevBottom = new int[0];
    private int mParentLeft;
    private int mParentRight;
    private int mParentTop;
    private int mParentBottom;

    public static class LayoutParams extends ViewGroup.MarginLayoutParams {
        public static final int UNSET = -1;

        public int leftToLeft = UNSET;
        public int leftToRight = UNSET;
        public int rightToLeft = UNSET;
        public int rightToRight = UNSET;
        public int startToStart = UNSET;
        public int startToEnd = UNSET;
        public int endToStart = UNSET;
        public int endToEnd = UNSET;
        public int topToTop = UNSET;
        public int topToBottom = UNSET;
        public int bottomToTop = UNSET;
        public int bottomToBottom = UNSET;
        public int baselineToBaseline = UNSET;
        public int baselineToTop = UNSET;
        public int baselineToBottom = UNSET;
        public int topToBaseline = UNSET;
        public int bottomToBaseline = UNSET;

        public float horizontalBias = 0.5f;
        public float verticalBias = 0.5f;
        public String dimensionRatio;
        public int visibility = View.VISIBLE;
        public boolean constrainedWidth;
        public boolean constrainedHeight;
        public int guideBegin = UNSET;
        public int guideEnd = UNSET;
        public float guidePercent = -1.0f;
        public float alpha = 1.0f;

        public int startMargin;
        public int endMargin;
        public int baselineMargin;
        public int goneLeftMargin = UNSET;
        public int goneRightMargin = UNSET;
        public int goneTopMargin = UNSET;
        public int goneBottomMargin = UNSET;
        public int goneStartMargin = UNSET;
        public int goneEndMargin = UNSET;
        public int goneBaselineMargin = UNSET;

        public LayoutParams(Context c, AttributeSet attrs) {
            super(c, attrs);
        }

        public LayoutParams(int width, int height) {
            super(width, height);
        }

        public LayoutParams(ViewGroup.LayoutParams source) {
            super(source);
        }

        public LayoutParams(ViewGroup.MarginLayoutParams source) {
            super(source);
        }

        public LayoutParams(LayoutParams source) {
            super(source);
            this.leftToLeft = source.leftToLeft;
            this.leftToRight = source.leftToRight;
            this.rightToLeft = source.rightToLeft;
            this.rightToRight = source.rightToRight;
            this.startToStart = source.startToStart;
            this.startToEnd = source.startToEnd;
            this.endToStart = source.endToStart;
            this.endToEnd = source.endToEnd;
            this.topToTop = source.topToTop;
            this.topToBottom = source.topToBottom;
            this.bottomToTop = source.bottomToTop;
            this.bottomToBottom = source.bottomToBottom;
            this.baselineToBaseline = source.baselineToBaseline;
            this.baselineToTop = source.baselineToTop;
            this.baselineToBottom = source.baselineToBottom;
            this.topToBaseline = source.topToBaseline;
            this.bottomToBaseline = source.bottomToBaseline;
            this.horizontalBias = source.horizontalBias;
            this.verticalBias = source.verticalBias;
            this.dimensionRatio = source.dimensionRatio;
            this.visibility = source.visibility;
            this.constrainedWidth = source.constrainedWidth;
            this.constrainedHeight = source.constrainedHeight;
            this.guideBegin = source.guideBegin;
            this.guideEnd = source.guideEnd;
            this.guidePercent = source.guidePercent;
            this.alpha = source.alpha;
        }

        public void validate() {}

        public void resolveLayoutDirection(int layoutDirection) {}
    }

    public ConstraintLayout(Context context) {
        super(context);
    }

    public ConstraintLayout(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public ConstraintLayout(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs, defStyleAttr);
    }

    public void setConstraintSet(ConstraintSet set) {
        mConstraintSet = set;
        if (set != null) {
            set.applyTo(this);
        }
    }

    public ConstraintSet getConstraintSet() {
        return mConstraintSet;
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

    private void ensureLayoutParams() {
        int count = getChildCount();
        for (int i = 0; i < count; i++) {
            View child = getChildAt(i);
            if (child == null) {
                continue;
            }
            ViewGroup.LayoutParams raw = child.getLayoutParams();
            if (!(raw instanceof LayoutParams)) {
                LayoutParams lp;
                if (raw instanceof MarginLayoutParams) {
                    lp = new LayoutParams((MarginLayoutParams) raw);
                } else if (raw != null) {
                    lp = new LayoutParams(raw);
                } else {
                    lp = new LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT);
                }
                child.setLayoutParams(lp);
            }
        }
    }

    private void ensureArrays(int count) {
        if (mIds.length >= count) {
            return;
        }
        int size = count < 8 ? 8 : count;
        mIds = new int[size];
        mCurLeft = new int[size];
        mCurRight = new int[size];
        mCurTop = new int[size];
        mCurBottom = new int[size];
        mPrevLeft = new int[size];
        mPrevRight = new int[size];
        mPrevTop = new int[size];
        mPrevBottom = new int[size];
    }

    private int indexOfId(int id) {
        if (id == PARENT_ID) {
            return -1;
        }
        int count = getChildCount();
        for (int i = 0; i < count; i++) {
            View child = getChildAt(i);
            if (child != null && child.getId() == id) {
                return i;
            }
        }
        return -1;
    }

    private int targetX(int targetId, int side) {
        if (targetId == PARENT_ID) {
            return side == SIDE_RIGHT ? mParentRight : mParentLeft;
        }
        int idx = indexOfId(targetId);
        if (idx < 0) {
            return side == SIDE_RIGHT ? mParentRight : mParentLeft;
        }
        return side == SIDE_RIGHT ? mPrevRight[idx] : mPrevLeft[idx];
    }

    private int targetY(int targetId, int side) {
        if (targetId == PARENT_ID) {
            return side == SIDE_BOTTOM ? mParentBottom : mParentTop;
        }
        int idx = indexOfId(targetId);
        if (idx < 0) {
            return side == SIDE_BOTTOM ? mParentBottom : mParentTop;
        }
        return side == SIDE_BOTTOM ? mPrevBottom[idx] : mPrevTop[idx];
    }

    private void solve(int width, int height) {
        int count = getChildCount();
        ensureArrays(count);
        if (count == 0) {
            return;
        }
        mParentLeft = getPaddingLeft();
        mParentRight = width - getPaddingRight();
        mParentTop = getPaddingTop();
        mParentBottom = height - getPaddingBottom();
        if (mParentRight < mParentLeft) {
            mParentRight = mParentLeft;
        }
        if (mParentBottom < mParentTop) {
            mParentBottom = mParentTop;
        }
        for (int i = 0; i < count; i++) {
            View child = getChildAt(i);
            mIds[i] = child == null ? 0 : child.getId();
            int w = child == null ? 0 : child.getMeasuredWidth();
            int h = child == null ? 0 : child.getMeasuredHeight();
            mCurLeft[i] = mParentLeft;
            mCurTop[i] = mParentTop;
            mCurRight[i] = mParentLeft + w;
            mCurBottom[i] = mParentTop + h;
            mPrevLeft[i] = mCurLeft[i];
            mPrevRight[i] = mCurRight[i];
            mPrevTop[i] = mCurTop[i];
            mPrevBottom[i] = mCurBottom[i];
        }
        int iterations = count + 4;
        if (iterations < 4) {
            iterations = 4;
        }
        if (iterations > 16) {
            iterations = 16;
        }
        for (int iter = 0; iter < iterations; iter++) {
            for (int i = 0; i < count; i++) {
                View child = getChildAt(i);
                if (child == null) {
                    continue;
                }
                LayoutParams lp = (LayoutParams) child.getLayoutParams();
                if (lp == null) {
                    lp = new LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                            ViewGroup.LayoutParams.WRAP_CONTENT);
                }
                if (child.getVisibility() == View.GONE) {
                    mCurLeft[i] = mParentLeft;
                    mCurRight[i] = mParentLeft;
                    mCurTop[i] = mParentTop;
                    mCurBottom[i] = mParentTop;
                    continue;
                }
                int measuredW = child.getMeasuredWidth();
                int measuredH = child.getMeasuredHeight();
                if (measuredW < 0) {
                    measuredW = 0;
                }
                if (measuredH < 0) {
                    measuredH = 0;
                }

                int leftTarget = -1;
                int leftSide = SIDE_LEFT;
                if (lp.leftToLeft != LayoutParams.UNSET) {
                    leftTarget = lp.leftToLeft;
                    leftSide = SIDE_LEFT;
                } else if (lp.leftToRight != LayoutParams.UNSET) {
                    leftTarget = lp.leftToRight;
                    leftSide = SIDE_RIGHT;
                } else if (lp.startToStart != LayoutParams.UNSET) {
                    leftTarget = lp.startToStart;
                    leftSide = SIDE_LEFT;
                } else if (lp.startToEnd != LayoutParams.UNSET) {
                    leftTarget = lp.startToEnd;
                    leftSide = SIDE_RIGHT;
                }
                int rightTarget = -1;
                int rightSide = SIDE_RIGHT;
                if (lp.rightToLeft != LayoutParams.UNSET) {
                    rightTarget = lp.rightToLeft;
                    rightSide = SIDE_LEFT;
                } else if (lp.rightToRight != LayoutParams.UNSET) {
                    rightTarget = lp.rightToRight;
                    rightSide = SIDE_RIGHT;
                } else if (lp.endToStart != LayoutParams.UNSET) {
                    rightTarget = lp.endToStart;
                    rightSide = SIDE_LEFT;
                } else if (lp.endToEnd != LayoutParams.UNSET) {
                    rightTarget = lp.endToEnd;
                    rightSide = SIDE_RIGHT;
                }
                int topTarget = -1;
                int topSide = SIDE_TOP;
                if (lp.topToTop != LayoutParams.UNSET) {
                    topTarget = lp.topToTop;
                    topSide = SIDE_TOP;
                } else if (lp.topToBottom != LayoutParams.UNSET) {
                    topTarget = lp.topToBottom;
                    topSide = SIDE_BOTTOM;
                } else if (lp.baselineToBaseline != LayoutParams.UNSET) {
                    topTarget = lp.baselineToBaseline;
                    topSide = SIDE_BOTTOM;
                }
                int bottomTarget = -1;
                int bottomSide = SIDE_BOTTOM;
                if (lp.bottomToTop != LayoutParams.UNSET) {
                    bottomTarget = lp.bottomToTop;
                    bottomSide = SIDE_TOP;
                } else if (lp.bottomToBottom != LayoutParams.UNSET) {
                    bottomTarget = lp.bottomToBottom;
                    bottomSide = SIDE_BOTTOM;
                }

                int leftM = lp.leftMargin;
                if (leftM == 0 && lp.startMargin != 0) {
                    leftM = lp.startMargin;
                }
                int rightM = lp.rightMargin;
                if (rightM == 0 && lp.endMargin != 0) {
                    rightM = lp.endMargin;
                }
                int topM = lp.topMargin;
                int bottomM = lp.bottomMargin;

                int left;
                int right;
                boolean hasLeft = leftTarget >= 0;
                boolean hasRight = rightTarget >= 0;
                if (hasLeft && hasRight) {
                    int lv = targetX(leftTarget, leftSide);
                    int rv = targetX(rightTarget, rightSide);
                    int avail = rv - lv - leftM - rightM;
                    if (avail < 0) {
                        avail = 0;
                    }
                    int w;
                    if (lp.width == 0) {
                        w = avail;
                    } else {
                        w = measuredW;
                    }
                    if (w > avail) {
                        w = avail;
                    }
                    if (w < 0) {
                        w = 0;
                    }
                    int free = avail - w;
                    float bias = lp.horizontalBias;
                    if (bias < 0f) {
                        bias = 0f;
                    }
                    if (bias > 1f) {
                        bias = 1f;
                    }
                    left = lv + leftM + (int) (free * bias + 0.5f);
                    right = left + w;
                } else if (hasLeft) {
                    int lv = targetX(leftTarget, leftSide);
                    int w = lp.width > 0 ? lp.width : measuredW;
                    left = lv + leftM;
                    right = left + w;
                } else if (hasRight) {
                    int rv = targetX(rightTarget, rightSide);
                    int w = lp.width > 0 ? lp.width : measuredW;
                    right = rv - rightM;
                    left = right - w;
                } else {
                    int w = lp.width > 0 ? lp.width : measuredW;
                    left = mParentLeft + leftM;
                    right = left + w;
                }

                int top;
                int bottom;
                boolean hasTop = topTarget >= 0;
                boolean hasBottom = bottomTarget >= 0;
                if (hasTop && hasBottom) {
                    int tv = targetY(topTarget, topSide);
                    int bv = targetY(bottomTarget, bottomSide);
                    int avail = bv - tv - topM - bottomM;
                    if (avail < 0) {
                        avail = 0;
                    }
                    int h;
                    if (lp.height == 0) {
                        h = avail;
                    } else {
                        h = measuredH;
                    }
                    if (h > avail) {
                        h = avail;
                    }
                    if (h < 0) {
                        h = 0;
                    }
                    int free = avail - h;
                    float bias = lp.verticalBias;
                    if (bias < 0f) {
                        bias = 0f;
                    }
                    if (bias > 1f) {
                        bias = 1f;
                    }
                    top = tv + topM + (int) (free * bias + 0.5f);
                    bottom = top + h;
                } else if (hasTop) {
                    int tv = targetY(topTarget, topSide);
                    int h = lp.height > 0 ? lp.height : measuredH;
                    top = tv + topM;
                    bottom = top + h;
                } else if (hasBottom) {
                    int bv = targetY(bottomTarget, bottomSide);
                    int h = lp.height > 0 ? lp.height : measuredH;
                    bottom = bv - bottomM;
                    top = bottom - h;
                } else {
                    int h = lp.height > 0 ? lp.height : measuredH;
                    top = mParentTop + topM;
                    bottom = top + h;
                }

                mCurLeft[i] = left;
                mCurRight[i] = right;
                mCurTop[i] = top;
                mCurBottom[i] = bottom;
            }
            for (int i = 0; i < count; i++) {
                mPrevLeft[i] = mCurLeft[i];
                mPrevRight[i] = mCurRight[i];
                mPrevTop[i] = mCurTop[i];
                mPrevBottom[i] = mCurBottom[i];
            }
        }
    }

    private void measureChildrenForConstraints(int widthMeasureSpec, int heightMeasureSpec) {
        int widthMode = MeasureSpec.getMode(widthMeasureSpec);
        int heightMode = MeasureSpec.getMode(heightMeasureSpec);
        int widthSize = MeasureSpec.getSize(widthMeasureSpec);
        int heightSize = MeasureSpec.getSize(heightMeasureSpec);
        int paddingH = getPaddingLeft() + getPaddingRight();
        int paddingV = getPaddingTop() + getPaddingBottom();
        int availableW = widthMode == MeasureSpec.UNSPECIFIED ? 0 : Math.max(0, widthSize - paddingH);
        int availableH = heightMode == MeasureSpec.UNSPECIFIED ? 0 : Math.max(0, heightSize - paddingV);
        int count = getChildCount();
        for (int i = 0; i < count; i++) {
            View child = getChildAt(i);
            if (child == null) {
                continue;
            }
            LayoutParams lp = (LayoutParams) child.getLayoutParams();
            if (lp == null) {
                lp = new LayoutParams(ViewGroup.LayoutParams.WRAP_CONTENT,
                        ViewGroup.LayoutParams.WRAP_CONTENT);
            }
            int childWSpec;
            if (lp.width > 0) {
                childWSpec = MeasureSpec.makeMeasureSpec(lp.width, MeasureSpec.EXACTLY);
            } else if (lp.width == ViewGroup.LayoutParams.MATCH_PARENT) {
                childWSpec = MeasureSpec.makeMeasureSpec(availableW, MeasureSpec.EXACTLY);
            } else {
                childWSpec = MeasureSpec.makeMeasureSpec(availableW, MeasureSpec.AT_MOST);
            }
            int childHSpec;
            if (lp.height > 0) {
                childHSpec = MeasureSpec.makeMeasureSpec(lp.height, MeasureSpec.EXACTLY);
            } else if (lp.height == ViewGroup.LayoutParams.MATCH_PARENT) {
                childHSpec = MeasureSpec.makeMeasureSpec(availableH, MeasureSpec.EXACTLY);
            } else {
                childHSpec = MeasureSpec.makeMeasureSpec(availableH, MeasureSpec.AT_MOST);
            }
            child.measure(childWSpec, childHSpec);
        }
    }

    @Override
    public void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        int widthMode = MeasureSpec.getMode(widthMeasureSpec);
        int heightMode = MeasureSpec.getMode(heightMeasureSpec);
        int widthSize = MeasureSpec.getSize(widthMeasureSpec);
        int heightSize = MeasureSpec.getSize(heightMeasureSpec);
        ensureLayoutParams();
        measureChildrenForConstraints(widthMeasureSpec, heightMeasureSpec);
        int solveWidth = widthMode == MeasureSpec.UNSPECIFIED ? 0 : widthSize;
        int solveHeight = heightMode == MeasureSpec.UNSPECIFIED ? 0 : heightSize;
        solve(solveWidth, solveHeight);
        int count = getChildCount();
        for (int i = 0; i < count; i++) {
            View child = getChildAt(i);
            if (child == null) {
                continue;
            }
            LayoutParams lp = (LayoutParams) child.getLayoutParams();
            if (lp == null) {
                continue;
            }
            int w = mCurRight[i] - mCurLeft[i];
            int h = mCurBottom[i] - mCurTop[i];
            if (lp.width == 0 && w > 0) {
                child.measure(MeasureSpec.makeMeasureSpec(w, MeasureSpec.EXACTLY),
                        MeasureSpec.makeMeasureSpec(h > 0 ? h : child.getMeasuredHeight(),
                                h > 0 ? MeasureSpec.EXACTLY : MeasureSpec.AT_MOST));
            } else if (lp.height == 0 && h > 0) {
                child.measure(MeasureSpec.makeMeasureSpec(child.getMeasuredWidth(),
                                MeasureSpec.EXACTLY),
                        MeasureSpec.makeMeasureSpec(h, MeasureSpec.EXACTLY));
            }
        }
        solve(solveWidth, solveHeight);
        int desiredW = 0;
        int desiredH = 0;
        for (int i = 0; i < count; i++) {
            View child = getChildAt(i);
            if (child == null || child.getVisibility() == View.GONE) {
                continue;
            }
            if (mCurRight[i] > desiredW) {
                desiredW = mCurRight[i];
            }
            if (mCurBottom[i] > desiredH) {
                desiredH = mCurBottom[i];
            }
        }
        desiredW += getPaddingRight();
        desiredH += getPaddingBottom();
        int resolvedW;
        if (widthMode == MeasureSpec.EXACTLY) {
            resolvedW = widthSize;
        } else if (widthMode == MeasureSpec.AT_MOST) {
            resolvedW = desiredW < widthSize ? desiredW : widthSize;
        } else {
            resolvedW = desiredW;
        }
        int resolvedH;
        if (heightMode == MeasureSpec.EXACTLY) {
            resolvedH = heightSize;
        } else if (heightMode == MeasureSpec.AT_MOST) {
            resolvedH = desiredH < heightSize ? desiredH : heightSize;
        } else {
            resolvedH = desiredH;
        }
        setMeasuredDimension(resolvedW, resolvedH);
    }

    @Override
    public void onLayout(boolean changed, int l, int t, int r, int b) {
        ensureLayoutParams();
        int width = r - l;
        int height = b - t;
        solve(width, height);
        int count = getChildCount();
        for (int i = 0; i < count; i++) {
            View child = getChildAt(i);
            if (child == null) {
                continue;
            }
            if (child.getVisibility() == View.GONE) {
                child.layout(0, 0, 0, 0);
                continue;
            }
            child.layout(mCurLeft[i], mCurTop[i], mCurRight[i], mCurBottom[i]);
        }
    }
}
