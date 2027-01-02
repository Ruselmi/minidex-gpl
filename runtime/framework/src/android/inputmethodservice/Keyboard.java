package android.inputmethodservice;

import java.util.ArrayList;
import java.util.List;

public class Keyboard {
    public static final int KEYCODE_SHIFT = -1;
    public static final int KEYCODE_DELETE = -5;
    public static final int KEYCODE_ENTER = -4;
    public static final int KEYCODE_SPACE = 32;
    public static final int KEYCODE_SYMBOL = -2;
    public static final int KEYCODE_MODE_CHANGE = -3;
    public static final int KEYCODE_CANCEL = -3;

    public static class Key {
        public int[] codes;
        public int width;
        public int height;
        public int gap;
        public int x;
        public int y;
        public boolean modifier;
        public boolean sticky;

        public Key() {}

        public Key(int[] codes) {
            this.codes = codes;
        }

        public boolean isInside(int x, int y) {
            return x >= this.x && x < this.x + width && y >= this.y && y < this.y + height;
        }

        public int squaredDistanceFrom(int x, int y) {
            int dx = this.x + width / 2 - x;
            int dy = this.y + height / 2 - y;
            return dx * dx + dy * dy;
        }
    }

    public static class Row {
        public int rowEdgeFlags;
        public int mode;
        public int defaultHeight;
        public int defaultWidth;
        public int horizontalGap;
        public int verticalGap;
        public final List<Key> keys = new ArrayList<Key>();

        public Row() {}
    }

    private final List<Key> keys = new ArrayList<Key>();
    private final List<Row> rows = new ArrayList<Row>();
    private int shiftState;
    private boolean shifted;

    public Keyboard() {}

    public List<Key> getKeys() {
        return keys;
    }

    public List<Row> getRows() {
        return rows;
    }

    public int getShiftState() {
        return shiftState;
    }

    public void setShiftState(int shiftState) {
        this.shiftState = shiftState;
    }

    public boolean isShifted() {
        return shifted || shiftState != 0;
    }

    public void setShifted(boolean shifted) {
        this.shifted = shifted;
    }

    public int getModifierState() {
        return shiftState;
    }

    public int[] getNearestKeys(int x, int y) {
        int count = 0;
        for (int i = 0; i < keys.size(); i++) {
            Key k = keys.get(i);
            if (k != null && k.isInside(x, y)) {
                count++;
            }
        }
        int[] out = new int[count];
        int idx = 0;
        for (int i = 0; i < keys.size(); i++) {
            Key k = keys.get(i);
            if (k != null && k.isInside(x, y)) {
                out[idx++] = i;
            }
        }
        return out;
    }

    public int getHeight() {
        int h = 0;
        for (int i = 0; i < rows.size(); i++) {
            Row r = rows.get(i);
            if (r != null) {
                h += r.defaultHeight + r.verticalGap;
            }
        }
        return h;
    }

    public int getMinWidth() {
        int w = 0;
        for (int i = 0; i < rows.size(); i++) {
            Row r = rows.get(i);
            if (r == null) {
                continue;
            }
            int rowWidth = 0;
            for (int j = 0; j < r.keys.size(); j++) {
                Key k = r.keys.get(j);
                if (k != null) {
                    rowWidth += k.width + k.gap;
                }
            }
            if (rowWidth > w) {
                w = rowWidth;
            }
        }
        return w;
    }
}
