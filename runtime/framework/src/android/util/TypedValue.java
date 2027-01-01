package android.util;

public class TypedValue {
    public static final int TYPE_NULL = 0x00;
    public static final int TYPE_REFERENCE = 0x01;
    public static final int TYPE_ATTRIBUTE = 0x02;
    public static final int TYPE_STRING = 0x03;
    public static final int TYPE_FLOAT = 0x04;
    public static final int TYPE_DIMENSION = 0x05;
    public static final int TYPE_FRACTION = 0x06;
    public static final int TYPE_DYNAMIC_REFERENCE = 0x07;
    public static final int TYPE_DYNAMIC_ATTRIBUTE = 0x08;
    public static final int TYPE_INT_DEC = 0x10;
    public static final int TYPE_INT_HEX = 0x11;
    public static final int TYPE_INT_BOOLEAN = 0x12;
    public static final int TYPE_INT_COLOR_ARGB8 = 0x1c;
    public static final int TYPE_INT_COLOR_RGB8 = 0x1d;
    public static final int TYPE_INT_COLOR_ARGB4 = 0x1e;
    public static final int TYPE_INT_COLOR_RGB4 = 0x1f;

    public static final int COMPLEX_UNIT_PX = 0;
    public static final int COMPLEX_UNIT_DIP = 1;
    public static final int COMPLEX_UNIT_SP = 2;
    public static final int COMPLEX_UNIT_PT = 3;
    public static final int COMPLEX_UNIT_IN = 4;
    public static final int COMPLEX_UNIT_MM = 5;
    public static final int COMPLEX_UNIT_SHIFT = 0;
    public static final int COMPLEX_UNIT_MASK = 0xf;
    public static final int COMPLEX_RADIX_SHIFT = 4;
    public static final int COMPLEX_RADIX_MASK = 0x3;
    public static final int COMPLEX_MANTISSA_SHIFT = 8;
    public static final int COMPLEX_MANTISSA_MASK = 0xffffff;
    public static final float COMPLEX_RADIX_23p0 = 0;
    public static final float COMPLEX_RADIX_16p7 = 1f;
    public static final float COMPLEX_RADIX_8p15 = 2f;
    public static final float COMPLEX_RADIX_0p23 = 3f;
    public static final float COMPLEX_MANTISSA_MULT = 1.0f / (1 << 24);
    public static float[] RADIX_MULTS = new float[] {
        COMPLEX_MANTISSA_MULT, COMPLEX_MANTISSA_MULT / (1 << 7),
        COMPLEX_MANTISSA_MULT / (1 << 15), COMPLEX_MANTISSA_MULT / (1 << 23)
    };

    public int type;
    public int data;
    public int assetCookie;
    public int resourceId;
    public int changingConfigurations;
    public int density;
    public CharSequence string;
    public Object obj;

    public TypedValue() {}

    public final float getFloat() {
        return Float.intBitsToFloat(data);
    }

    public final float getDimension(DisplayMetrics metrics) {
        float value = complexToFloat(data);
        int unit = data & COMPLEX_UNIT_MASK;
        if (unit == COMPLEX_UNIT_DIP) {
            return value * (metrics != null ? metrics.density : 1f);
        }
        if (unit == COMPLEX_UNIT_SP) {
            return value * (metrics != null ? metrics.scaledDensity : 1f);
        }
        if (unit == COMPLEX_UNIT_PT) {
            return value * (metrics != null ? metrics.xdpi : 160f) * (1.0f / 72);
        }
        if (unit == COMPLEX_UNIT_IN) {
            return value * (metrics != null ? metrics.xdpi : 160f);
        }
        if (unit == COMPLEX_UNIT_MM) {
            return value * (metrics != null ? metrics.xdpi : 160f) * (1.0f / 25.4f);
        }
        return value;
    }

    public float getFraction(float base, float pbase) {
        return complexToFloat(data) * base;
    }

    public static float complexToFloat(int complex) {
        return (complex & (COMPLEX_MANTISSA_MASK << COMPLEX_MANTISSA_SHIFT))
                * RADIX_MULTS[(complex >> COMPLEX_RADIX_SHIFT) & COMPLEX_RADIX_MASK];
    }

    public static float applyDimension(int unit, float value, DisplayMetrics metrics) {
        float density = metrics != null ? metrics.density : 1f;
        float scaledDensity = metrics != null ? metrics.scaledDensity : 1f;
        float xdpi = metrics != null ? metrics.xdpi : 160f;
        if (unit == COMPLEX_UNIT_PX) {
            return value;
        }
        if (unit == COMPLEX_UNIT_DIP) {
            return value * density;
        }
        if (unit == COMPLEX_UNIT_SP) {
            return value * scaledDensity;
        }
        if (unit == COMPLEX_UNIT_PT) {
            return value * xdpi * (1.0f / 72);
        }
        if (unit == COMPLEX_UNIT_IN) {
            return value * xdpi;
        }
        if (unit == COMPLEX_UNIT_MM) {
            return value * xdpi * (1.0f / 25.4f);
        }
        return value;
    }

    public static int complexToDimensionPixelSize(int data, DisplayMetrics metrics) {
        float value = complexToFloat(data) * (metrics != null ? metrics.density : 1f);
        int res = (int) (value >= 0 ? value + 0.5f : value - 0.5f);
        if (res != 0) {
            return res;
        }
        if (value == 0) {
            return 0;
        }
        return value > 0 ? 1 : -1;
    }

    public void setTo(TypedValue other) {
        if (other != null) {
            type = other.type;
            data = other.data;
            assetCookie = other.assetCookie;
            resourceId = other.resourceId;
            changingConfigurations = other.changingConfigurations;
            density = other.density;
            string = other.string;
            obj = other.obj;
        }
    }

    public CharSequence coerceToString() {
        if (type == TYPE_STRING) {
            return string;
        }
        if (type == TYPE_NULL) {
            return null;
        }
        return String.valueOf(data);
    }
}
