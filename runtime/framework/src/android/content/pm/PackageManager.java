package android.content.pm;

import android.content.ComponentName;
import android.content.Intent;
import android.content.res.Resources;
import android.graphics.drawable.Drawable;

import java.util.ArrayList;
import java.util.List;

public class PackageManager {
    public static final int PERMISSION_GRANTED = 0;
    public static final int PERMISSION_DENIED = -1;

    public static final int GET_ACTIVITIES = 1;
    public static final int GET_RECEIVERS = 2;
    public static final int GET_SERVICES = 4;
    public static final int GET_PROVIDERS = 8;
    public static final int GET_INSTRUMENTATION = 16;
    public static final int GET_INTENT_FILTERS = 32;
    public static final int GET_SIGNATURES = 64;
    public static final int GET_META_DATA = 128;
    public static final int GET_SHARED_LIBRARY_FILES = 1024;
    public static final int GET_PERMISSIONS = 4096;
    public static final int MATCH_DEFAULT_ONLY = 65536;
    public static final int MATCH_ALL = 131072;
    public static final int MATCH_SYSTEM_ONLY = 1048576;

    public static final int COMPONENT_ENABLED_STATE_DEFAULT = 0;
    public static final int COMPONENT_ENABLED_STATE_ENABLED = 1;
    public static final int COMPONENT_ENABLED_STATE_DISABLED = 2;
    public static final int COMPONENT_ENABLED_STATE_DISABLED_USER = 3;
    public static final int COMPONENT_ENABLED_STATE_DISABLED_UNTIL_USED = 4;

    public static final String FEATURE_ANDROID_AUTOMOTIVE = "android.hardware.type.automotive";
    public static final String FEATURE_BLUETOOTH = "android.hardware.bluetooth";
    public static final String FEATURE_CAMERA = "android.hardware.camera";
    public static final String FEATURE_LOCATION = "android.hardware.location";
    public static final String FEATURE_NFC = "android.hardware.nfc";
    public static final String FEATURE_TELEPHONY = "android.hardware.telephony";
    public static final String FEATURE_TOUCHSCREEN = "android.hardware.touchscreen";
    public static final String FEATURE_WIFI = "android.hardware.wifi";

    public static class NameNotFoundException extends Exception {
        public NameNotFoundException() {}

        public NameNotFoundException(String name) {
            super(name);
        }
    }

    public static class PackageInfoFlags {
        private final long value;

        private PackageInfoFlags(long value) {
            this.value = value;
        }

        public static PackageInfoFlags of(long value) {
            return new PackageInfoFlags(value);
        }

        public long getValue() {
            return value;
        }
    }

    public static class ApplicationInfoFlags {
        private final long value;

        private ApplicationInfoFlags(long value) {
            this.value = value;
        }

        public static ApplicationInfoFlags of(long value) {
            return new ApplicationInfoFlags(value);
        }

        public long getValue() {
            return value;
        }
    }

    public static abstract class OnChecksumsReadyListener {
        public abstract void onChecksumsReady(List<Object> checksums);
    }

    public PackageManager() {}

    public int checkPermission(String permName, String pkgName) {
        return PERMISSION_GRANTED;
    }

    public int checkSelfPermission(String permName) {
        return PERMISSION_GRANTED;
    }

    public boolean hasSystemFeature(String name) {
        return false;
    }

    public boolean hasSystemFeature(String name, int version) {
        return false;
    }

    public PackageInfo getPackageInfo(String packageName, int flags) {
        return new PackageInfo(packageName);
    }

    public PackageInfo getPackageInfo(String packageName, PackageInfoFlags flags) {
        return getPackageInfo(packageName, 0);
    }

    public ApplicationInfo getApplicationInfo(String packageName, int flags) {
        return new ApplicationInfo(packageName);
    }

    public ApplicationInfo getApplicationInfo(String packageName, ApplicationInfoFlags flags) {
        return getApplicationInfo(packageName, 0);
    }

    public CharSequence getApplicationLabel(ApplicationInfo info) {
        if (info == null) {
            return "";
        }
        return info.loadLabel(this);
    }

    public Drawable getApplicationIcon(ApplicationInfo info) {
        return null;
    }

    public Drawable getApplicationIcon(String packageName) {
        return null;
    }

    public Drawable getDefaultActivityIcon() {
        return null;
    }

    public Drawable getDrawable(String packageName, int resid, ApplicationInfo appInfo) {
        return null;
    }

    public ActivityInfo getActivityInfo(ComponentName component, int flags) {
        ActivityInfo info = new ActivityInfo();
        if (component != null) {
            info.name = component.getClassName();
            info.packageName = component.getPackageName();
            info.applicationInfo = new ApplicationInfo(info.packageName);
        }
        return info;
    }

    public ActivityInfo getReceiverInfo(ComponentName component, int flags) {
        ActivityInfo info = new ActivityInfo();
        if (component != null) {
            info.name = component.getClassName();
            info.packageName = component.getPackageName();
        }
        return info;
    }

    public ServiceInfo getServiceInfo(ComponentName component, int flags) {
        ServiceInfo info = new ServiceInfo();
        if (component != null) {
            info.name = component.getClassName();
            info.packageName = component.getPackageName();
        }
        return info;
    }

    public ProviderInfo getProviderInfo(ComponentName component, int flags) {
        ProviderInfo info = new ProviderInfo();
        if (component != null) {
            info.name = component.getClassName();
            info.packageName = component.getPackageName();
        }
        return info;
    }

    public List<PackageInfo> getInstalledPackages(int flags) {
        java.util.ArrayList<PackageInfo> out = new java.util.ArrayList<PackageInfo>();
        return out;
    }

    public List<PackageInfo> getInstalledPackages(PackageInfoFlags flags) {
        return getInstalledPackages(0);
    }

    public List<ResolveInfo> queryIntentActivities(Intent intent, int flags) {
        return new ArrayList<ResolveInfo>();
    }

    public List<ResolveInfo> queryIntentServices(Intent intent, int flags) {
        return new ArrayList<ResolveInfo>();
    }

    public List<ResolveInfo> queryIntentContentProviders(Intent intent, int flags) {
        return new ArrayList<ResolveInfo>();
    }

    public List<ResolveInfo> queryIntentActivityOptions(
            ComponentName caller, Intent[] specifics, Intent intent, int flags) {
        return new ArrayList<ResolveInfo>();
    }

    public ResolveInfo resolveActivity(Intent intent, int flags) {
        ResolveInfo ri = new ResolveInfo();
        ActivityInfo info = new ActivityInfo();
        info.packageName = "";
        info.name = "";
        ri.activityInfo = info;
        return ri;
    }

    public ResolveInfo resolveService(Intent intent, int flags) {
        ResolveInfo ri = new ResolveInfo();
        ServiceInfo info = new ServiceInfo();
        info.packageName = "";
        info.name = "";
        ri.serviceInfo = info;
        return ri;
    }

    public ProviderInfo resolveContentProvider(String name, int flags) {
        ProviderInfo info = new ProviderInfo();
        info.packageName = "";
        info.name = name != null ? name : "";
        return info;
    }

    public int getComponentEnabledSetting(ComponentName componentName) {
        return COMPONENT_ENABLED_STATE_DEFAULT;
    }

    public void setComponentEnabledSetting(ComponentName componentName, int newState, int flags) {}

    public String getInstallerPackageName(String packageName) {
        return "";
    }

    public boolean isInstantApp() {
        return false;
    }

    public boolean isInstantApp(String packageName) {
        return false;
    }

    public String getNameForUid(int uid) {
        return "";
    }

    public String[] getPackagesForUid(int uid) {
        return new String[0];
    }

    public Intent getLaunchIntentForPackage(String packageName) {
        return null;
    }

    public Resources getResourcesForApplication(String appPackageName) {
        return new Resources();
    }

    public PackageInstaller getPackageInstaller() {
        return new PackageInstaller();
    }

    public InstallSourceInfo getInstallSourceInfo(String packageName) {
        return new InstallSourceInfo(null, packageName);
    }

    public void requestChecksums(
            String packageName,
            boolean includeBaseApk,
            int apkCertificateDigestSha256,
            List<Object> certificates,
            OnChecksumsReadyListener onChecksumsReadyListener) {}
}
