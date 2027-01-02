package android.widget;

import android.content.Context;
import android.view.ViewGroup;

public class GridLayout extends ViewGroup {
    public static final int UNDEFINED = Integer.MIN_VALUE;
    public static final int HORIZONTAL = 0;
    public static final int VERTICAL = 1;
    public static final int ALIGN_BOUNDS = 0;
    public static final int ALIGN_MARGINS = 1;

    private int columnCount = UNDEFINED;
    private int rowCount = UNDEFINED;
    private int orientation = HORIZONTAL;
    private int alignmentMode = ALIGN_MARGINS;
    private boolean useDefaultMargins;
    private boolean rowOrderPreserved = true;
    private boolean columnOrderPreserved = true;

    public GridLayout() {
        this(null);
    }

    public GridLayout(Context context) {
        super(context);
    }

    public GridLayout(Context context, android.util.AttributeSet attrs) {
        super(context);
    }

    public GridLayout(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        super(context);
    }

    public void setColumnCount(int columnCount) {
        this.columnCount = columnCount;
    }

    public int getColumnCount() {
        return columnCount;
    }

    public void setRowCount(int rowCount) {
        this.rowCount = rowCount;
    }

    public int getRowCount() {
        return rowCount;
    }

    public void setOrientation(int orientation) {
        this.orientation = orientation;
    }

    public int getOrientation() {
        return orientation;
    }

    public void setAlignmentMode(int alignmentMode) {
        this.alignmentMode = alignmentMode;
    }

    public int getAlignmentMode() {
        return alignmentMode;
    }

    public void setUseDefaultMargins(boolean useDefaultMargins) {
        this.useDefaultMargins = useDefaultMargins;
    }

    public boolean getUseDefaultMargins() {
        return useDefaultMargins;
    }

    public void setRowOrderPreserved(boolean rowOrderPreserved) {
        this.rowOrderPreserved = rowOrderPreserved;
    }

    public boolean isRowOrderPreserved() {
        return rowOrderPreserved;
    }

    public void setColumnOrderPreserved(boolean columnOrderPreserved) {
        this.columnOrderPreserved = columnOrderPreserved;
    }

    public boolean isColumnOrderPreserved() {
        return columnOrderPreserved;
    }

    public static class Spec {
        private final int start;
        private final int size;
        private final float weight;
        private final boolean undefined;

        private Spec(int start, int size, float weight, boolean undefined) {
            this.start = start;
            this.size = size;
            this.weight = weight;
            this.undefined = undefined;
        }

        public static Spec spec(int start, int size) {
            return new Spec(start, size, 1.0f, false);
        }

        public static Spec spec(int start, int size, float weight) {
            return new Spec(start, size, weight, false);
        }

        public static Spec spec(int start, float weight) {
            return new Spec(start, UNDEFINED, weight, false);
        }
    }

    public static class LayoutParams extends ViewGroup.MarginLayoutParams {
        public Spec rowSpec;
        public Spec columnSpec;

        public LayoutParams(int width, int height) {
            super(width, height);
        }

        public LayoutParams(Context context, android.util.AttributeSet attrs) {
            super(context, attrs);
        }

        public LayoutParams(Spec rowSpec, Spec columnSpec) {
            super(WRAP_CONTENT, WRAP_CONTENT);
            this.rowSpec = rowSpec;
            this.columnSpec = columnSpec;
        }

        public LayoutParams(ViewGroup.LayoutParams source) {
            super(source);
        }

        public void setGravity(int gravity) {}

        public int getGravity() {
            return -1;
        }
    }
}
