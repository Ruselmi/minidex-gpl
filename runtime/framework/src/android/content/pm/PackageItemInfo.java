package android.content.pm;

import android.graphics.drawable.Drawable;

public class PackageItemInfo {
    public String name;
    public String packageName;
    public int labelRes;
    public CharSequence nonLocalizedLabel;
    public int icon;
    public int logo;
    public int banner;

    public PackageItemInfo() {}

    public CharSequence loadLabel(PackageManager pm) {
        if (nonLocalizedLabel != null) {
            return nonLocalizedLabel;
        }
        return name != null ? name : "";
    }

    public Drawable loadIcon(PackageManager pm) {
        return null;
    }

    public Drawable loadBanner(PackageManager pm) {
        return null;
    }

    public android.content.res.XmlResourceParser loadXmlMetaData(android.content.pm.PackageManager p0, java.lang.String p1) { return null; }
}
