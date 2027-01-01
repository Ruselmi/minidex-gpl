package android.content.pm;

public class PackageInfo {
    public String packageName;
    public String versionName = "1.0";
    public int versionCode = 1;
    public long longVersionCode = 1L;
    public int minSdkVersion;
    public int targetSdkVersion = 37;
    public ApplicationInfo applicationInfo;
    public long firstInstallTime;
    public long lastUpdateTime;
    public String[] permissions;
    public String[] requestedPermissions;
    public int[] requestedPermissionsFlags;
    public String sharedUserId;
    public int sharedUserLabel;
    public android.content.pm.Signature[] signatures;
    public ActivityInfo[] activities;
    public ActivityInfo[] receivers;
    public ServiceInfo[] services;
    public ProviderInfo[] providers;
    public FeatureInfo[] reqFeatures;
    public int installLocation;
    public SigningInfo signingInfo;
    public String[] configPreferences;
    public boolean isStub;

    public static final android.os.Parcelable.Creator<PackageInfo> CREATOR =
            new android.os.Parcelable.Creator<PackageInfo>() {
                public PackageInfo createFromParcel(android.os.Parcel source) {
                    return new PackageInfo();
                }

                public PackageInfo[] newArray(int size) {
                    return new PackageInfo[size];
                }
            };

    public PackageInfo() {}

    public PackageInfo(String packageName) {
        this.packageName = packageName;
        this.applicationInfo = new ApplicationInfo(packageName);
    }
}
