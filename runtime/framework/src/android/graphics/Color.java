package android.graphics;

public class Color {
    public static final int BLACK = 0xFF000000;
    public static final int DKGRAY = 0xFF444444;
    public static final int GRAY = 0xFF888888;
    public static final int LTGRAY = 0xFFCCCCCC;
    public static final int WHITE = 0xFFFFFFFF;
    public static final int RED = 0xFFFF0000;
    public static final int GREEN = 0xFF00FF00;
    public static final int BLUE = 0xFF0000FF;
    public static final int YELLOW = 0xFFFFFF00;
    public static final int CYAN = 0xFF00FFFF;
    public static final int MAGENTA = 0xFFFF00FF;
    public static final int TRANSPARENT = 0x00000000;

    public Color() {}

    public static int rgb(int red, int green, int blue) {
        return 0xFF000000 | ((red & 0xFF) << 16) | ((green & 0xFF) << 8) | (blue & 0xFF);
    }

    public static int argb(int alpha, int red, int green, int blue) {
        return ((alpha & 0xFF) << 24) | ((red & 0xFF) << 16) | ((green & 0xFF) << 8) | (blue & 0xFF);
    }

    public static int alpha(int color) {
        return (color >>> 24) & 0xFF;
    }

    public static int red(int color) {
        return (color >> 16) & 0xFF;
    }

    public static int green(int color) {
        return (color >> 8) & 0xFF;
    }

    public static int blue(int color) {
        return color & 0xFF;
    }

    public static int parseColor(String colorString) {
        if (colorString == null || colorString.length() == 0) {
            return BLACK;
        }
        int start = 0;
        int value = 0;
        int digits = 0;
        if (colorString.length() == 7 || colorString.length() == 9) {
            if (colorString.charAt(0) == '#') {
                start = 1;
            }
        }
        if (start == 1 && colorString.length() == 9) {
            value = 0;
        } else if (start == 1) {
            value = 0xFF000000;
        }
        for (int i = start; i < colorString.length(); i++) {
            int d = hexDigit(colorString.charAt(i));
            if (d < 0) {
                return BLACK;
            }
            value = (value << 4) | d;
            digits++;
        }
        if (digits == 0) {
            return BLACK;
        }
        return value;
    }

    private static int hexDigit(char c) {
        if (c >= '0' && c <= '9') {
            return c - '0';
        }
        if (c >= 'a' && c <= 'f') {
            return c - 'a' + 10;
        }
        if (c >= 'A' && c <= 'F') {
            return c - 'A' + 10;
        }
        return -1;
    }

    public static void colorToHSV(int color, float[] hsv) {
        if (hsv == null || hsv.length < 3) {
            return;
        }
        int r = red(color);
        int g = green(color);
        int b = blue(color);
        int max = Math.max(r, Math.max(g, b));
        int min = Math.min(r, Math.min(g, b));
        float delta = (float) (max - min);
        float h;
        if (delta == 0f) {
            h = 0f;
        } else if (max == r) {
            h = 60f * (((float) (g - b)) / delta);
        } else if (max == g) {
            h = 60f * (((float) (b - r)) / delta + 2f);
        } else {
            h = 60f * (((float) (r - g)) / delta + 4f);
        }
        if (h < 0f) {
            h += 360f;
        }
        float s = max == 0 ? 0f : delta / (float) max;
        hsv[0] = h;
        hsv[1] = s;
        hsv[2] = ((float) max) / 255f;
    }

    public static int HSVToColor(float[] hsv) {
        return HSVToColor(0xFF, hsv);
    }

    public static int HSVToColor(int alpha, float[] hsv) {
        if (hsv == null || hsv.length < 3) {
            return 0;
        }
        float h = hsv[0];
        float s = hsv[1];
        float v = hsv[2];
        if (s < 0f) s = 0f;
        if (s > 1f) s = 1f;
        if (v < 0f) v = 0f;
        if (v > 1f) v = 1f;
        if (h < 0f) h = 0f;
        if (h >= 360f) h = h - 360f * ((int) (h / 360f));
        float c = v * s;
        float hh = h / 60f;
        int sector = (int) hh;
        if (sector > 5) sector = 5;
        float f = hh - sector;
        float x = c * (1f - Math.abs(f - 1f));
        float m = v - c;
        float rf;
        float gf;
        float bf;
        if (sector == 0) {
            rf = c; gf = x; bf = 0f;
        } else if (sector == 1) {
            rf = x; gf = c; bf = 0f;
        } else if (sector == 2) {
            rf = 0f; gf = c; bf = x;
        } else if (sector == 3) {
            rf = 0f; gf = x; bf = c;
        } else if (sector == 4) {
            rf = x; gf = 0f; bf = c;
        } else {
            rf = c; gf = 0f; bf = x;
        }
        int r = (int) ((rf + m) * 255f + 0.5f);
        int g = (int) ((gf + m) * 255f + 0.5f);
        int b = (int) ((bf + m) * 255f + 0.5f);
        if (r < 0) r = 0;
        if (r > 255) r = 255;
        if (g < 0) g = 0;
        if (g > 255) g = 255;
        if (b < 0) b = 0;
        if (b > 255) b = 255;
        return argb(alpha, r, g, b);
    }
}
