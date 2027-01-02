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
        return new Theme(this);
    }

    /**
     * Encoded attributes of a style resource (parent chain included):
     * one entry per attribute, formatted {@code attrId:dataType:data:text}.
     * Backed by the native string-array lookup on style bags.
     */
    public String[] getThemeStyleEntries(int styleId) {
        if (styleId == 0) {
            return new String[0];
        }
        String[] entries = getStringArray(styleId);
        return entries != null ? entries : new String[0];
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
        return new android.graphics.drawable.ColorDrawable(0xff000000);
    }

    public android.graphics.drawable.Drawable getDrawable(int id, Theme theme) {
        return getDrawable(id);
    }

    public android.graphics.drawable.Drawable getDrawableForDensity(int id, int density, Theme theme) {
        return getDrawable(id);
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
        private final Resources resources;
        private int[] styles = new int[0];

        public Theme() {
            this(new Resources());
        }

        Theme(Resources resources) {
            this.resources = resources != null ? resources : new Resources();
        }

        public void applyStyle(int resId, boolean force) {
            if (resId == 0) {
                return;
            }
            int[] next = new int[styles.length + 1];
            for (int i = 0; i < styles.length; i++) {
                next[i] = styles[i];
            }
            next[styles.length] = resId;
            styles = next;
        }

        public void setTo(Theme other) {
            if (other == null) {
                return;
            }
            int[] copy = new int[other.styles.length];
            for (int i = 0; i < copy.length; i++) {
                copy[i] = other.styles[i];
            }
            styles = copy;
        }

        public TypedArray obtainStyledAttributes(int[] attrs) {
            return obtainStyledAttributes(0, attrs);
        }

        public TypedArray obtainStyledAttributes(int resid, int[] attrs) {
            return resolve(attrs, resid);
        }

        public TypedArray obtainStyledAttributes(android.util.AttributeSet set, int[] attrs, int defStyleAttr, int defStyleRes) {
            int style = defStyleRes;
            if (style == 0 && defStyleAttr != 0) {
                android.util.TypedValue tv = new android.util.TypedValue();
                resolveAttribute(defStyleAttr, tv, true);
                if (tv.type == android.util.TypedValue.TYPE_REFERENCE
                        || tv.type == android.util.TypedValue.TYPE_DYNAMIC_REFERENCE) {
                    style = tv.data;
                }
            }
            return resolve(attrs, style);
        }

        public android.graphics.drawable.Drawable getDrawable(int resId) {
            return new android.graphics.drawable.ColorDrawable(0xff000000);
        }

        public int getColor(int resId, int defaultColor) {
            android.util.TypedValue tv = new android.util.TypedValue();
            resolveAttribute(resId, tv, true);
            if (tv.type >= android.util.TypedValue.TYPE_INT_COLOR_ARGB8
                    && tv.type <= android.util.TypedValue.TYPE_INT_COLOR_RGB4) {
                return tv.data;
            }
            if (tv.type == android.util.TypedValue.TYPE_INT_DEC
                    || tv.type == android.util.TypedValue.TYPE_INT_HEX) {
                return tv.data;
            }
            return defaultColor;
        }

        public void resolveAttribute(int resid, android.util.TypedValue outValue, boolean resolveRefs) {
            if (outValue == null) {
                return;
            }
            TypedArray ta = obtainStyledAttributes(new int[] { resid });
            android.util.TypedValue tv = ta.peekValue(0);
            if (tv != null && tv.type != android.util.TypedValue.TYPE_NULL) {
                outValue.type = tv.type;
                outValue.data = tv.data;
                outValue.string = tv.string;
            } else {
                outValue.type = android.util.TypedValue.TYPE_NULL;
                outValue.data = 0;
                outValue.string = null;
            }
        }

        public boolean resolveAttribute(int resid, android.util.TypedValue outValue, boolean resolveRefs, boolean resolveRefs2) {
            resolveAttribute(resid, outValue, resolveRefs);
            return outValue != null && outValue.type != android.util.TypedValue.TYPE_NULL;
        }

        public android.content.res.Resources getResources() {
            return resources;
        }

        public int hashCode() {
            return 0;
        }

        public void rebase() {}

        private TypedArray resolve(int[] attrs, int resid) {
            String[][] chains = new String[styles.length + 2][];
            int n = 0;
            if (resid != 0) {
                chains[n++] = resources.getThemeStyleEntries(resid);
            }
            for (int i = styles.length - 1; i >= 0; i--) {
                chains[n++] = resources.getThemeStyleEntries(styles[i]);
            }
            int cap = 0;
            for (int i = 0; i < n; i++) {
                if (chains[i] != null) {
                    cap += chains[i].length;
                }
            }
            int[] attrIds = new int[cap];
            int[] attrTypes = new int[cap];
            int[] attrData = new int[cap];
            String[] attrText = new String[cap];
            int m = 0;
            for (int i = 0; i < n; i++) {
                String[] chain = chains[i];
                if (chain == null) {
                    continue;
                }
                for (String entry : chain) {
                    int p1 = entry.indexOf(':');
                    int p2 = entry.indexOf(':', p1 + 1);
                    int p3 = entry.indexOf(':', p2 + 1);
                    if (p1 < 0 || p2 < 0 || p3 < 0) {
                        continue;
                    }
                    int attr = Integer.parseInt(entry.substring(0, p1));
                    boolean seen = false;
                    for (int k = 0; k < m; k++) {
                        if (attrIds[k] == attr) {
                            seen = true;
                            break;
                        }
                    }
                    if (seen) {
                        continue;
                    }
                    attrIds[m] = attr;
                    attrTypes[m] = Integer.parseInt(entry.substring(p1 + 1, p2));
                    attrData[m] = (int) Long.parseLong(entry.substring(p2 + 1, p3));
                    attrText[m] = entry.substring(p3 + 1);
                    m++;
                }
            }
            int len = attrs == null ? 0 : attrs.length;
            int[] types = new int[len];
            int[] data = new int[len];
            String[] strings = new String[len];
            for (int i = 0; i < len; i++) {
                int idx = indexOfAttr(attrIds, m, attrs[i]);
                int depth = 0;
                while (idx >= 0
                        && (attrTypes[idx] == android.util.TypedValue.TYPE_ATTRIBUTE
                                || attrTypes[idx] == android.util.TypedValue.TYPE_DYNAMIC_ATTRIBUTE)
                        && depth < 16) {
                    idx = indexOfAttr(attrIds, m, attrData[idx]);
                    depth++;
                }
                if (idx < 0) {
                    types[i] = android.util.TypedValue.TYPE_NULL;
                    data[i] = 0;
                    strings[i] = null;
                } else {
                    types[i] = attrTypes[idx];
                    data[i] = attrData[idx];
                    strings[i] = attrTypes[idx] == android.util.TypedValue.TYPE_STRING ? attrText[idx] : null;
                }
            }
            return new TypedArray(types, data, strings);
        }

        private static int indexOfAttr(int[] ids, int count, int attr) {
            for (int i = 0; i < count; i++) {
                if (ids[i] == attr) {
                    return i;
                }
            }
            return -1;
        }
}

    public void addLoaders(android.content.res.loader.ResourcesLoader[] p0) {}
    public static class NotFoundException {
        public NotFoundException(java.lang.String p0) {}
    }
}
