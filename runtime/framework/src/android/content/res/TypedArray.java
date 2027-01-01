package android.content.res;

public class TypedArray {
    private final int[] ints;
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
        this.flagsDefaultOn = false;
    }

    public TypedArray(int[] ints, boolean flagsDefaultOn) {
        this.ints = ints != null ? ints : new int[0];
        this.strings = new String[0];
        this.flagsDefaultOn = flagsDefaultOn;
    }

    public int length() {
        return ints.length > strings.length ? ints.length : strings.length;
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
        return ints[index] != 0;
    }

    public boolean getBoolean(int index) {
        return getBoolean(index, false);
    }

    public float getDimension(int index, float defValue) {
        if (index < 0 || index >= ints.length) {
            return defValue;
        }
        return (float) ints[index];
    }

    public float getDimension(int index) {
        return getDimension(index, 0f);
    }

    public int getDimensionPixelSize(int index, int defValue) {
        return getInt(index, defValue);
    }

    public int getDimensionPixelSize(int index) {
        return getInt(index, 0);
    }

    public int getDimensionPixelOffset(int index, int defValue) {
        return getInt(index, defValue);
    }

    public int getDimensionPixelOffset(int index) {
        return getInt(index, 0);
    }

    public int getResourceId(int index, int defValue) {
        return getInt(index, defValue);
    }

    public int getResourceId(int index) {
        return getInt(index, 0);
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
        return Float.intBitsToFloat(ints[index]);
    }

    public int getColor(int index, int defValue) {
        return getInt(index, defValue);
    }

    public int getColor(int index) {
        return getInt(index, 0);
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
            tv.type = android.util.TypedValue.TYPE_INT_DEC;
            tv.data = ints[index];
        }
        return tv;
    }

    public int getIndexCount() {
        return ints.length > strings.length ? ints.length : strings.length;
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
            outValue.type = android.util.TypedValue.TYPE_INT_DEC;
            outValue.data = ints[index];
            return true;
        }
        if (index >= 0 && index < strings.length && strings[index] != null) {
            outValue.type = android.util.TypedValue.TYPE_STRING;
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
        if (index >= 0 && index < ints.length) {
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
        if (index >= 0 && index < ints.length) {
            return android.util.TypedValue.TYPE_INT_DEC;
        }
        return android.util.TypedValue.TYPE_NULL;
    }

    public int getChangingConfigurations() {
        return 0;
    }
}
