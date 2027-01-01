package android.content.pm;

public class ApplicationInfo extends PackageItemInfo {
    public static final int FLAG_SYSTEM = 1;
    public static final int FLAG_DEBUGGABLE = 2;
    public static final int FLAG_ALLOW_BACKUP = 32768;

    public int flags;
    public int targetSdkVersion = 37;
    public int minSdkVersion = 21;
    public int versionCode;
    public String versionName;
    public int uid;
    public String processName;
    public String dataDir = "/data";
    public String sourceDir = "";
    public String publicSourceDir = "";
    public boolean enabled = true;
    public int theme;
    public int descriptionRes;
    public int category;
    public android.os.Bundle metaData = new android.os.Bundle();
    public String nativeLibraryDir = "/data/app/lib";
    public String taskAffinity;
    public int installLocation;
    public int requiresSmallestWidthDp;
    public int largestWidthLimitDp;

    public static final android.os.Parcelable.Creator<ApplicationInfo> CREATOR =
            new android.os.Parcelable.Creator<ApplicationInfo>() {
                public ApplicationInfo createFromParcel(android.os.Parcel source) {
                    return new ApplicationInfo();
                }

                public ApplicationInfo[] newArray(int size) {
                    return new ApplicationInfo[size];
                }
            };

    public ApplicationInfo() {}

    public ApplicationInfo(String packageName) {
        this.packageName = packageName;
        this.name = packageName;
    }
}
