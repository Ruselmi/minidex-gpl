package android.content.pm;

public class ComponentInfo extends PackageItemInfo {
    public ApplicationInfo applicationInfo;
    public String processName;
    public int descriptionRes;
    public boolean enabled = true;
    public boolean exported;
    public boolean directBootAware;
    public int iconRes;

    public ComponentInfo() {}

    public int getIconResource() {
        return icon != 0 ? icon : iconRes;
    }
}
