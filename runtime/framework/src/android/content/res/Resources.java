package android.content.res;

import android.util.DisplayMetrics;

public class Resources {
    private DisplayMetrics displayMetrics;

    public Resources() {}

    public DisplayMetrics getDisplayMetrics() {
        if (displayMetrics == null) {
            displayMetrics = new DisplayMetrics();
        }
        return displayMetrics;
    }

    public Configuration getConfiguration() {
        return new Configuration();
    }

    public String getString(int id) {
        return "";
    }

    public String getString(int id, Object... formatArgs) {
        return "";
    }

    public int getLayout(int id) {
        return id;
    }

    public float getDimension(int id) {
        return 0.0f;
    }

    public int getDimensionPixelSize(int id) {
        return 0;
    }

    public int getColor(int id) {
        return 0xff000000;
    }

    public int getDimensionPixelOffset(int id) {
        return 0;
    }

    public int getIdentifier(String name, String defType, String defPackage) {
        return 0;
    }

    public boolean getBoolean(int id) {
        return false;
    }

    public String[] getStringArray(int id) {
        return new String[0];
    }

    public CharSequence getText(int id) {
        return "";
    }

    public String getResourceName(int resid) {
        return "";
    }

    public static Resources getSystem() {
        return new Resources();
    }

    public String getResourceEntryName(int resid) {
        return "";
    }

    public void getValue(int id, android.util.TypedValue outValue, boolean resolveRefs) {
        if (outValue != null) {
            outValue.type = android.util.TypedValue.TYPE_NULL;
            outValue.data = 0;
        }
    }

    public TypedArray obtainAttributes(android.util.AttributeSet set, int[] attrs) {
        return new TypedArray();
    }

    public Theme newTheme() {
        return new Theme();
    }

    public String getResourcePackageName(int resid) {
        return "";
    }

    public int getInteger(int id) {
        return 0;
    }

    public String getResourceTypeName(int resid) {
        return "";
    }

    public android.graphics.drawable.Drawable getDrawable(int id) {
        return null;
    }

    public android.graphics.drawable.Drawable getDrawable(int id, Theme theme) {
        return null;
    }

    public android.graphics.drawable.Drawable getDrawableForDensity(int id, int density, Theme theme) {
        return null;
    }

    public int getColor(int id, Theme theme) {
        return getColor(id);
    }

    public ColorStateList getColorStateList(int id) {
        return ColorStateList.valueOf(getColor(id));
    }

    public ColorStateList getColorStateList(int id, Theme theme) {
        return getColorStateList(id);
    }

    public int[] getIntArray(int id) {
        return new int[0];
    }

    public TypedArray obtainTypedArray(int id) {
        return new TypedArray();
    }

    public java.io.InputStream openRawResource(int id) {
        return null;
    }

    public AssetFileDescriptor openRawResourceFd(int id) {
        return null;
    }

    public String getQuantityString(int id, int quantity, Object... formatArgs) {
        return "";
    }

    public String getQuantityString(int id, int quantity) {
        return "";
    }

    public AssetManager getAssets() {
        return new AssetManager();
    }

    public void updateConfiguration(Configuration config, DisplayMetrics metrics) {}

    public XmlResourceParser getXml(int id) {
        return null;
    }

    public XmlResourceParser getAnimation(int id) {
        return null;
    }

    public void parseBundleExtra(String tagName, android.util.AttributeSet attrs, android.os.Bundle outBundle) {}

    public void addLoaders(Object... loaders) {}

    public static final class Theme {
        public Theme() {}

        public void applyStyle(int resId, boolean force) {}

        public void setTo(Theme other) {}

        public TypedArray obtainStyledAttributes(int[] attrs) {
            return new TypedArray(new int[attrs == null ? 0 : attrs.length], true);
        }

        public TypedArray obtainStyledAttributes(int resid, int[] attrs) {
            return new TypedArray(new int[attrs == null ? 0 : attrs.length], true);
        }

        public TypedArray obtainStyledAttributes(android.util.AttributeSet set, int[] attrs, int defStyleAttr, int defStyleRes) {
            return new TypedArray();
        }

        public android.graphics.drawable.Drawable getDrawable(int resId) {
            return null;
        }

        public int getColor(int resId, int defaultColor) {
            return defaultColor;
        }

        public void resolveAttribute(int resid, android.util.TypedValue outValue, boolean resolveRefs) {
            if (outValue != null) {
                outValue.type = android.util.TypedValue.TYPE_NULL;
                outValue.data = 0;
            }
        }

        public boolean resolveAttribute(int resid, android.util.TypedValue outValue, boolean resolveRefs, boolean resolveRefs2) {
            return false;
        }
    
    public android.content.res.Resources getResources() { return null; }
    public int hashCode() { return 0; }
    public void rebase() {}
}

    public void addLoaders(android.content.res.loader.ResourcesLoader[] p0) {}
    public static class NotFoundException {
        public NotFoundException(java.lang.String p0) {}
    }
}
