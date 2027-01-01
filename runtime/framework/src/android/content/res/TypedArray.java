package android.content.res;

import android.util.TypedValue;

public class TypedArray {
    private final int[] ints;
    private final int[] types;
    private final String[] strings;
    private final boolean flagsDefaultOn;
    private boolean recycled;

    public TypedArray() {
        this(new int[0], new String[0]);
    }

    public TypedArray(int[] ints) {
        this(ints, new String[0]);
    }

    public TypedArray(int[] ints, String[] strings) {
        this.ints = ints != null ? ints : new int[0];
        this.strings = strings != null ? strings : new String[0];
        this.types = intTypes(this.ints.length);
        this.flagsDefaultOn = false;
    }

    public TypedArray(int[] ints, boolean flagsDefaultOn) {
        this.ints = ints != null ? ints : new int[0];
        this.strings = new String[0];
        this.types = intTypes(this.ints.length);
        this.flagsDefaultOn = flagsDefaultOn;
    }

    /** Parallel typed entries: `data` holds the numeric value for index i. */
    public TypedArray(int[] types, int[] data, String[] strings) {
        this.types = types != null ? types : new int[0];
        this.ints = data != null ? data : new int[0];
        this.strings = strings != null ? strings : new String[0];
        this.flagsDefaultOn = false;
    }

    private static int[] intTypes(int n) {
        int[] out = new int[n];
        for (int i = 0; i < n; i++) {
            out[i] = TypedValue.TYPE_INT_DEC;
        }
        return out;
    }

    private static boolean isIntType(int type) {
        return type >= TypedValue.TYPE_INT_DEC && type <= 0x1f;
    }

    private static boolean isColorType(int type) {
        return type >= TypedValue.TYPE_INT_COLOR_ARGB8 && type <= TypedValue.TYPE_INT_COLOR_RGB4;
    }

    private static float complexToFloat(int complex) {
        int mantissa = complex & (0xffffff << 8);
        int radix = (complex >> 4) & 3;
        float mult = 1.0f / 256.0f;
        if (radix == 1) {
            mult /= 128.0f;
        } else if (radix == 2) {
            mult /= 32768.0f;
        } else if (radix == 3) {
            mult /= 8388608.0f;
        }
        return mantissa * mult;
    }

    private static int complexToDimensionPixelSize(int complex) {
        float value = complexToFloat(complex);
        int res = (int) (value >= 0 ? value + 0.5f : value - 0.5f);
        if (res != 0) {
            return res;
        }
        if (value == 0) {
            return 0;
        }
        return value > 0 ? 1 : -1;
    }

    private int typeAt(int index) {
        if (index >= 0 && index < types.length) {
            return types[index];
        }
        return TypedValue.TYPE_NULL;
    }

    public int length() {
        int n = ints.length;
        if (strings.length > n) {
            n = strings.length;
        }
        if (types.length > n) {
            n = types.length;
        }
        return n;
    }

    public boolean hasValue(int index) {
        return index >= 0 && index < length();
    }

    public String getString(int index) {
        if (index < 0 || index >= strings.length) {
            return null;
        }
        return strings[index];
    }

    public int getInt(int index, int defValue) {
        if (index < 0 || index >= ints.length) {
            return defValue;
        }
        int type = typeAt(index);
        if (type == TypedValue.TYPE_NULL || type == TypedValue.TYPE_STRING) {
            return defValue;
        }
        return ints[index];
    }

    public int getInt(int index) {
        return getInt(index, 0);
    }

    public boolean getBoolean(int index, boolean defValue) {
        if (index < 0 || index >= ints.length) {
            return defValue;
        }
        if (flagsDefaultOn) {
            return true;
        }
        int type = typeAt(index);
        if (type == TypedValue.TYPE_NULL || type == TypedValue.TYPE_STRING) {
            return defValue;
        }
        return ints[index] != 0;
    }

    public boolean getBoolean(int index) {
        return getBoolean(index, false);
    }

    public float getDimension(int index, float defValue) {
        if (index < 0 || index >= ints.length) {
            return defValue;
        }
        int type = typeAt(index);
        if (type == TypedValue.TYPE_DIMENSION) {
            return complexToFloat(ints[index]);
        }
        if (isIntType(type)) {
            return (float) ints[index];
        }
        return defValue;
    }

    public float getDimension(int index) {
        return getDimension(index, 0f);
    }

    public int getDimensionPixelSize(int index, int defValue) {
        if (index < 0 || index >= ints.length) {
            return defValue;
        }
        if (typeAt(index) == TypedValue.TYPE_DIMENSION) {
            return complexToDimensionPixelSize(ints[index]);
        }
        return getInt(index, defValue);
    }

    public int getDimensionPixelSize(int index) {
        return getDimensionPixelSize(index, 0);
    }

    public int getDimensionPixelOffset(int index, int defValue) {
        if (index < 0 || index >= ints.length) {
            return defValue;
        }
        if (typeAt(index) == TypedValue.TYPE_DIMENSION) {
            return (int) complexToFloat(ints[index]);
        }
        return getInt(index, defValue);
    }

    public int getDimensionPixelOffset(int index) {
        return getDimensionPixelOffset(index, 0);
    }

    public int getResourceId(int index, int defValue) {
        if (index < 0 || index >= ints.length) {
            return defValue;
        }
        int type = typeAt(index);
        if (type == TypedValue.TYPE_NULL || type == TypedValue.TYPE_STRING) {
            return defValue;
        }
        return ints[index];
    }

    public int getResourceId(int index) {
        return getResourceId(index, 0);
    }

    public void recycle() {
        recycled = true;
    }

    public boolean isRecycled() {
        return recycled;
    }

    public float getFloat(int index, float defValue) {
        if (index < 0 || index >= ints.length) {
            return defValue;
        }
        if (typeAt(index) == TypedValue.TYPE_FLOAT) {
            return Float.intBitsToFloat(ints[index]);
        }
        return defValue;
    }

    public int getColor(int index, int defValue) {
        if (index < 0 || index >= ints.length) {
            return defValue;
        }
        int type = typeAt(index);
        if (isColorType(type) || isIntType(type)) {
            return ints[index];
        }
        return defValue;
    }

    public int getColor(int index) {
        return getColor(index, 0);
    }

    public int getInteger(int index, int defValue) {
        return getInt(index, defValue);
    }

    public int getInteger(int index) {
        return getInt(index, 0);
    }

    public android.graphics.drawable.Drawable getDrawable(int index) {
        return null;
    }

    public android.util.TypedValue peekValue(int index) {
        android.util.TypedValue tv = new android.util.TypedValue();
        if (index >= 0 && index < ints.length) {
            int type = typeAt(index);
            if (type != TypedValue.TYPE_NULL) {
                tv.type = type;
                tv.data = ints[index];
                if (type == TypedValue.TYPE_STRING && index < strings.length) {
                    tv.string = strings[index];
                }
            }
        }
        return tv;
    }

    public int getIndexCount() {
        return length();
    }

    public int getIndex(int at) {
        return at;
    }

    public int getLayoutDimension(int index, int defValue) {
        return getInt(index, defValue);
    }

    public CharSequence[] getTextArray(int index) {
        if (index < 0 || index >= strings.length || strings[index] == null) {
            return null;
        }
        return new CharSequence[] { strings[index] };
    }

    public boolean getValue(int index, android.util.TypedValue outValue) {
        if (outValue == null) {
            return false;
        }
        if (index >= 0 && index < ints.length) {
            int type = typeAt(index);
            if (type != TypedValue.TYPE_NULL) {
                outValue.type = type;
                outValue.data = ints[index];
                outValue.string = (type == TypedValue.TYPE_STRING && index < strings.length)
                        ? strings[index]
                        : null;
                return true;
            }
        }
        if (index >= 0 && index < strings.length && strings[index] != null) {
            outValue.type = TypedValue.TYPE_STRING;
            outValue.data = 0;
            outValue.string = strings[index];
            return true;
        }
        return false;
    }

    public CharSequence getText(int index) {
        if (index < 0 || index >= strings.length) {
            return null;
        }
        return strings[index];
    }

    public ColorStateList getColorStateList(int index) {
        if (index >= 0 && index < ints.length && typeAt(index) != TypedValue.TYPE_NULL) {
            return ColorStateList.valueOf(ints[index]);
        }
        return null;
    }

    public String getPositionDescription() {
        return "TypedArray@" + hashCode();
    }

    public android.content.res.Resources getResources() {
        return new android.content.res.Resources();
    }

    public int getType(int index) {
        return typeAt(index);
    }

    public int getChangingConfigurations() {
        return 0;
    }
}
