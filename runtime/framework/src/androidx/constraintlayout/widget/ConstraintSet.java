package androidx.constraintlayout.widget;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;
import java.util.ArrayList;

public class ConstraintSet {
    public static final int PARENT_ID = 0;
    public static final int UNSET = -1;

    public static final int LEFT = 1;
    public static final int RIGHT = 2;
    public static final int TOP = 3;
    public static final int BOTTOM = 4;
    public static final int START = 5;
    public static final int END = 6;
    public static final int BASELINE = 7;

    public static final int VISIBLE = 0;
    public static final int INVISIBLE = 4;
    public static final int GONE = 8;

    public static final int MATCH_CONSTRAINT = 0;
    public static final int MATCH_PARENT = -1;
    public static final int WRAP_CONTENT = -2;

    private static final class Constraint {
        int id;
        int leftToLeft = UNSET;
        int leftToRight = UNSET;
        int rightToLeft = UNSET;
        int rightToRight = UNSET;
        int startToStart = UNSET;
        int startToEnd = UNSET;
        int endToStart = UNSET;
        int endToEnd = UNSET;
        int topToTop = UNSET;
        int topToBottom = UNSET;
        int bottomToTop = UNSET;
        int bottomToBottom = UNSET;
        int baselineToBaseline = UNSET;
        int baselineToTop = UNSET;
        int baselineToBottom = UNSET;
        int topToBaseline = UNSET;
        int bottomToBaseline = UNSET;

        int leftMargin;
        int rightMargin;
        int topMargin;
        int bottomMargin;
        int startMargin;
        int endMargin;
        int baselineMargin;
        int goneLeftMargin = UNSET;
        int goneRightMargin = UNSET;
        int goneTopMargin = UNSET;
        int goneBottomMargin = UNSET;
        int goneStartMargin = UNSET;
        int goneEndMargin = UNSET;

        float horizontalBias = 0.5f;
        float verticalBias = 0.5f;
        String dimensionRatio;
        int visibility = VISIBLE;
        int width = WRAP_CONTENT;
        int height = WRAP_CONTENT;
        boolean constrainedWidth;
        boolean constrainedHeight;
        int guideBegin = UNSET;
        int guideEnd = UNSET;
        float guidePercent = -1.0f;
        float alpha = 1.0f;
        boolean alphaSet;
    }

    private final ArrayList<Constraint> mConstraints = new ArrayList<Constraint>();

    public ConstraintSet() {}

    private Constraint find(int viewId) {
        for (int i = 0; i < mConstraints.size(); i++) {
            Constraint c = mConstraints.get(i);
            if (c.id == viewId) {
                return c;
            }
        }
        Constraint c = new Constraint();
        c.id = viewId;
        mConstraints.add(c);
        return c;
    }

    public int size() {
        return mConstraints.size();
    }

    public boolean contains(int viewId) {
        for (int i = 0; i < mConstraints.size(); i++) {
            if (mConstraints.get(i).id == viewId) {
                return true;
            }
        }
        return false;
    }

    public void clone(ConstraintSet set) {
        mConstraints.clear();
        if (set == null) {
            return;
        }
        for (int i = 0; i < set.mConstraints.size(); i++) {
            Constraint src = set.mConstraints.get(i);
            Constraint c = new Constraint();
            copyConstraint(src, c);
            mConstraints.add(c);
        }
    }

    public void clone(Context context, int constraintLayoutId) {}

    public void clone(ConstraintLayout constraintLayout) {
        if (constraintLayout == null) {
            return;
        }
        mConstraints.clear();
        for (int i = 0; i < constraintLayout.getChildCount(); i++) {
            View child = constraintLayout.getChildAt(i);
            if (child == null) {
                continue;
            }
            ViewGroup.LayoutParams raw = child.getLayoutParams();
            if (!(raw instanceof ConstraintLayout.LayoutParams)) {
                continue;
            }
            ConstraintLayout.LayoutParams lp = (ConstraintLayout.LayoutParams) raw;
            Constraint c = find(child.getId());
            copyFromLayoutParams(lp, c);
        }
    }

    private static void copyConstraint(Constraint src, Constraint dst) {
        dst.id = src.id;
        dst.leftToLeft = src.leftToLeft;
        dst.leftToRight = src.leftToRight;
        dst.rightToLeft = src.rightToLeft;
        dst.rightToRight = src.rightToRight;
        dst.startToStart = src.startToStart;
        dst.startToEnd = src.startToEnd;
        dst.endToStart = src.endToStart;
        dst.endToEnd = src.endToEnd;
        dst.topToTop = src.topToTop;
        dst.topToBottom = src.topToBottom;
        dst.bottomToTop = src.bottomToTop;
        dst.bottomToBottom = src.bottomToBottom;
        dst.baselineToBaseline = src.baselineToBaseline;
        dst.baselineToTop = src.baselineToTop;
        dst.baselineToBottom = src.baselineToBottom;
        dst.topToBaseline = src.topToBaseline;
        dst.bottomToBaseline = src.bottomToBaseline;
        dst.leftMargin = src.leftMargin;
        dst.rightMargin = src.rightMargin;
        dst.topMargin = src.topMargin;
        dst.bottomMargin = src.bottomMargin;
        dst.startMargin = src.startMargin;
        dst.endMargin = src.endMargin;
        dst.baselineMargin = src.baselineMargin;
        dst.goneLeftMargin = src.goneLeftMargin;
        dst.goneRightMargin = src.goneRightMargin;
        dst.goneTopMargin = src.goneTopMargin;
        dst.goneBottomMargin = src.goneBottomMargin;
        dst.goneStartMargin = src.goneStartMargin;
        dst.goneEndMargin = src.goneEndMargin;
        dst.horizontalBias = src.horizontalBias;
        dst.verticalBias = src.verticalBias;
        dst.dimensionRatio = src.dimensionRatio;
        dst.visibility = src.visibility;
        dst.width = src.width;
        dst.height = src.height;
        dst.constrainedWidth = src.constrainedWidth;
        dst.constrainedHeight = src.constrainedHeight;
        dst.guideBegin = src.guideBegin;
        dst.guideEnd = src.guideEnd;
        dst.guidePercent = src.guidePercent;
        dst.alpha = src.alpha;
        dst.alphaSet = src.alphaSet;
    }

    private static void copyFromLayoutParams(ConstraintLayout.LayoutParams lp, Constraint c) {
        c.leftToLeft = lp.leftToLeft;
        c.leftToRight = lp.leftToRight;
        c.rightToLeft = lp.rightToLeft;
        c.rightToRight = lp.rightToRight;
        c.startToStart = lp.startToStart;
        c.startToEnd = lp.startToEnd;
        c.endToStart = lp.endToStart;
        c.endToEnd = lp.endToEnd;
        c.topToTop = lp.topToTop;
        c.topToBottom = lp.topToBottom;
        c.bottomToTop = lp.bottomToTop;
        c.bottomToBottom = lp.bottomToBottom;
        c.baselineToBaseline = lp.baselineToBaseline;
        c.baselineToTop = lp.baselineToTop;
        c.baselineToBottom = lp.baselineToBottom;
        c.topToBaseline = lp.topToBaseline;
        c.bottomToBaseline = lp.bottomToBaseline;
        c.leftMargin = lp.leftMargin;
        c.rightMargin = lp.rightMargin;
        c.topMargin = lp.topMargin;
        c.bottomMargin = lp.bottomMargin;
        c.startMargin = lp.startMargin;
        c.endMargin = lp.endMargin;
        c.baselineMargin = lp.baselineMargin;
        c.goneLeftMargin = lp.goneLeftMargin;
        c.goneRightMargin = lp.goneRightMargin;
        c.goneTopMargin = lp.goneTopMargin;
        c.goneBottomMargin = lp.goneBottomMargin;
        c.goneStartMargin = lp.goneStartMargin;
        c.goneEndMargin = lp.goneEndMargin;
        c.horizontalBias = lp.horizontalBias;
        c.verticalBias = lp.verticalBias;
        c.dimensionRatio = lp.dimensionRatio;
        c.visibility = lp.visibility;
        c.width = lp.width;
        c.height = lp.height;
        c.constrainedWidth = lp.constrainedWidth;
        c.constrainedHeight = lp.constrainedHeight;
        c.guideBegin = lp.guideBegin;
        c.guideEnd = lp.guideEnd;
        c.guidePercent = lp.guidePercent;
        c.alpha = lp.alpha;
        c.alphaSet = true;
    }

    private static void copyToLayoutParams(Constraint c, ConstraintLayout.LayoutParams lp) {
        lp.leftToLeft = c.leftToLeft;
        lp.leftToRight = c.leftToRight;
        lp.rightToLeft = c.rightToLeft;
        lp.rightToRight = c.rightToRight;
        lp.startToStart = c.startToStart;
        lp.startToEnd = c.startToEnd;
        lp.endToStart = c.endToStart;
        lp.endToEnd = c.endToEnd;
        lp.topToTop = c.topToTop;
        lp.topToBottom = c.topToBottom;
        lp.bottomToTop = c.bottomToTop;
        lp.bottomToBottom = c.bottomToBottom;
        lp.baselineToBaseline = c.baselineToBaseline;
        lp.baselineToTop = c.baselineToTop;
        lp.baselineToBottom = c.baselineToBottom;
        lp.topToBaseline = c.topToBaseline;
        lp.bottomToBaseline = c.bottomToBaseline;
        lp.leftMargin = c.leftMargin;
        lp.rightMargin = c.rightMargin;
        lp.topMargin = c.topMargin;
        lp.bottomMargin = c.bottomMargin;
        lp.startMargin = c.startMargin;
        lp.endMargin = c.endMargin;
        lp.baselineMargin = c.baselineMargin;
        lp.goneLeftMargin = c.goneLeftMargin;
        lp.goneRightMargin = c.goneRightMargin;
        lp.goneTopMargin = c.goneTopMargin;
        lp.goneBottomMargin = c.goneBottomMargin;
        lp.goneStartMargin = c.goneStartMargin;
        lp.goneEndMargin = c.goneEndMargin;
        lp.horizontalBias = c.horizontalBias;
        lp.verticalBias = c.verticalBias;
        lp.dimensionRatio = c.dimensionRatio;
        lp.visibility = c.visibility;
        lp.width = c.width;
        lp.height = c.height;
        lp.constrainedWidth = c.constrainedWidth;
        lp.constrainedHeight = c.constrainedHeight;
        lp.guideBegin = c.guideBegin;
        lp.guideEnd = c.guideEnd;
        lp.guidePercent = c.guidePercent;
        lp.alpha = c.alpha;
    }

    public void applyTo(ConstraintLayout constraintLayout) {
        if (constraintLayout == null) {
            return;
        }
        for (int i = 0; i < mConstraints.size(); i++) {
            Constraint c = mConstraints.get(i);
            View child = constraintLayout.findViewById(c.id);
            if (child == null) {
                continue;
            }
            ViewGroup.LayoutParams raw = child.getLayoutParams();
            ConstraintLayout.LayoutParams lp;
            if (raw instanceof ConstraintLayout.LayoutParams) {
                lp = (ConstraintLayout.LayoutParams) raw;
            } else if (raw != null) {
                lp = new ConstraintLayout.LayoutParams(raw);
            } else {
                lp = new ConstraintLayout.LayoutParams(
                        ViewGroup.LayoutParams.WRAP_CONTENT, ViewGroup.LayoutParams.WRAP_CONTENT);
            }
            copyToLayoutParams(c, lp);
            child.setLayoutParams(lp);
            child.setVisibility(c.visibility);
            if (c.alphaSet) {
                child.setAlpha(c.alpha);
            }
        }
    }

    public void load(Context context, int resourceId) {}

    public void connect(int startID, int startSide, int endID, int endSide, int margin) {
        Constraint c = find(startID);
        setTarget(c, startSide, endID, endSide);
        setSideMargin(c, startSide, margin);
    }

    public void connect(int startID, int startSide, int endID, int endSide) {
        connect(startID, startSide, endID, endSide, 0);
    }

    private static void setTarget(Constraint c, int startSide, int endID, int endSide) {
        switch (startSide) {
            case LEFT:
                if (endSide == LEFT) {
                    c.leftToLeft = endID;
                } else if (endSide == RIGHT) {
                    c.leftToRight = endID;
                }
                break;
            case RIGHT:
                if (endSide == LEFT) {
                    c.rightToLeft = endID;
                } else if (endSide == RIGHT) {
                    c.rightToRight = endID;
                }
                break;
            case START:
                if (endSide == START) {
                    c.startToStart = endID;
                } else if (endSide == END) {
                    c.startToEnd = endID;
                }
                break;
            case END:
                if (endSide == START) {
                    c.endToStart = endID;
                } else if (endSide == END) {
                    c.endToEnd = endID;
                }
                break;
            case TOP:
                if (endSide == TOP) {
                    c.topToTop = endID;
                } else if (endSide == BOTTOM) {
                    c.topToBottom = endID;
                }
                break;
            case BOTTOM:
                if (endSide == TOP) {
                    c.bottomToTop = endID;
                } else if (endSide == BOTTOM) {
                    c.bottomToBottom = endID;
                }
                break;
            case BASELINE:
                if (endSide == BASELINE) {
                    c.baselineToBaseline = endID;
                }
                break;
            default:
                break;
        }
    }

    private static void setSideMargin(Constraint c, int side, int value) {
        switch (side) {
            case LEFT:
                c.leftMargin = value;
                break;
            case RIGHT:
                c.rightMargin = value;
                break;
            case TOP:
                c.topMargin = value;
                break;
            case BOTTOM:
                c.bottomMargin = value;
                break;
            case START:
                c.startMargin = value;
                break;
            case END:
                c.endMargin = value;
                break;
            case BASELINE:
                c.baselineMargin = value;
                break;
            default:
                break;
        }
    }

    public void clear(int viewId, int anchor) {
        Constraint c = find(viewId);
        switch (anchor) {
            case LEFT:
            case START:
                c.leftToLeft = UNSET;
                c.leftToRight = UNSET;
                c.startToStart = UNSET;
                c.startToEnd = UNSET;
                break;
            case RIGHT:
            case END:
                c.rightToLeft = UNSET;
                c.rightToRight = UNSET;
                c.endToStart = UNSET;
                c.endToEnd = UNSET;
                break;
            case TOP:
                c.topToTop = UNSET;
                c.topToBottom = UNSET;
                break;
            case BOTTOM:
                c.bottomToTop = UNSET;
                c.bottomToBottom = UNSET;
                break;
            case BASELINE:
                c.baselineToBaseline = UNSET;
                break;
            default:
                break;
        }
    }

    public void clear(int viewId) {
        Constraint c = find(viewId);
        Constraint fresh = new Constraint();
        fresh.id = c.id;
        copyConstraint(fresh, c);
    }

    public void centerHorizontally(int viewId) {
        connect(viewId, LEFT, PARENT_ID, LEFT, 0);
        connect(viewId, RIGHT, PARENT_ID, RIGHT, 0);
    }

    public void centerHorizontally(int viewId, int toView) {
        connect(viewId, LEFT, toView, LEFT, 0);
        connect(viewId, RIGHT, toView, RIGHT, 0);
    }

    public void centerVertically(int viewId) {
        connect(viewId, TOP, PARENT_ID, TOP, 0);
        connect(viewId, BOTTOM, PARENT_ID, BOTTOM, 0);
    }

    public void centerVertically(int viewId, int toView) {
        connect(viewId, TOP, toView, TOP, 0);
        connect(viewId, BOTTOM, toView, BOTTOM, 0);
    }

    public void setMargin(int viewId, int anchor, int value) {
        setSideMargin(find(viewId), anchor, value);
    }

    public void setGoneMargin(int viewId, int anchor, int value) {
        Constraint c = find(viewId);
        switch (anchor) {
            case LEFT:
                c.goneLeftMargin = value;
                break;
            case RIGHT:
                c.goneRightMargin = value;
                break;
            case TOP:
                c.goneTopMargin = value;
                break;
            case BOTTOM:
                c.goneBottomMargin = value;
                break;
            case START:
                c.goneStartMargin = value;
                break;
            case END:
                c.goneEndMargin = value;
                break;
            default:
                break;
        }
    }

    public void setHorizontalBias(int viewId, float bias) {
        find(viewId).horizontalBias = bias;
    }

    public void setVerticalBias(int viewId, float bias) {
        find(viewId).verticalBias = bias;
    }

    public void setGuidelineBegin(int guidelineID, int margin) {
        Constraint c = find(guidelineID);
        c.guideBegin = margin;
        c.guideEnd = UNSET;
        c.guidePercent = -1.0f;
    }

    public void setGuidelineEnd(int guidelineID, int margin) {
        Constraint c = find(guidelineID);
        c.guideEnd = margin;
        c.guideBegin = UNSET;
        c.guidePercent = -1.0f;
    }

    public void setGuidelinePercent(int guidelineID, float ratio) {
        Constraint c = find(guidelineID);
        c.guidePercent = ratio;
        c.guideBegin = UNSET;
        c.guideEnd = UNSET;
    }

    public void setVisibility(int viewId, int visibility) {
        find(viewId).visibility = visibility;
    }

    public void setWidth(int viewId, int width) {
        find(viewId).width = width;
    }

    public void setHeight(int viewId, int height) {
        find(viewId).height = height;
    }

    public void constrainWidth(int viewId, int width) {
        find(viewId).width = width;
        find(viewId).constrainedWidth = true;
    }

    public void constrainHeight(int viewId, int height) {
        find(viewId).height = height;
        find(viewId).constrainedHeight = true;
    }

    public void setDimensionRatio(int viewId, String ratio) {
        find(viewId).dimensionRatio = ratio;
    }

    public void setAlpha(int viewId, float alpha) {
        Constraint c = find(viewId);
        c.alpha = alpha;
        c.alphaSet = true;
    }

    public int getVisibility(int viewId) {
        for (int i = 0; i < mConstraints.size(); i++) {
            if (mConstraints.get(i).id == viewId) {
                return mConstraints.get(i).visibility;
            }
        }
        return VISIBLE;
    }

    public float getHorizontalBias(int viewId) {
        for (int i = 0; i < mConstraints.size(); i++) {
            if (mConstraints.get(i).id == viewId) {
                return mConstraints.get(i).horizontalBias;
            }
        }
        return 0.5f;
    }

    public float getVerticalBias(int viewId) {
        for (int i = 0; i < mConstraints.size(); i++) {
            if (mConstraints.get(i).id == viewId) {
                return mConstraints.get(i).verticalBias;
            }
        }
        return 0.5f;
    }

    public void createHorizontalChain(int leftId, int leftSide, int rightId, int rightSide,
            int[] chainIds, float[] weights, int style) {}
}
