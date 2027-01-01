package android.content.pm;

import android.graphics.drawable.Drawable;

public class ResolveInfo {
    public ActivityInfo activityInfo;
    public ServiceInfo serviceInfo;
    public ProviderInfo providerInfo;
    public CharSequence nonLocalizedLabel;
    public int labelRes;
    public int icon;
    public String resolvePackageName;
    public int priority;
    public int preferredOrder;
    public int specificIndex = -1;
    public android.content.IntentFilter filter;
    public boolean isDefault;
    public int match;
    public String resolvePackageName2;
    public int iconRes;

    public ResolveInfo() {}

    public CharSequence loadLabel(PackageManager pm) {
        if (nonLocalizedLabel != null) {
            return nonLocalizedLabel;
        }
        if (activityInfo != null) {
            return activityInfo.loadLabel(pm);
        }
        if (serviceInfo != null) {
            return serviceInfo.loadLabel(pm);
        }
        return "";
    }

    public Drawable loadIcon(PackageManager pm) {
        return null;
    }
}
