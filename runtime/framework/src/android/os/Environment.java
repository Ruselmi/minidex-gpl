package android.os;

import java.io.File;

public class Environment {
    public static final String MEDIA_MOUNTED = "mounted";
    public static final String MEDIA_MOUNTED_READ_ONLY = "mounted_ro";
    public static final String MEDIA_UNMOUNTED = "unmounted";
    public static final String MEDIA_REMOVED = "removed";
    public static final String MEDIA_UNMOUNTABLE = "unmountable";
    public static final String MEDIA_BAD_REMOVAL = "bad_removal";
    public static final String MEDIA_SHARED = "shared";
    public static final String MEDIA_CHECKING = "checking";

    private static final File EXTERNAL_STORAGE = new File("/storage/emulated/0");
    private static final File DATA_DIRECTORY = new File("/data");
    private static final File DOWNLOAD_CACHE_DIRECTORY = new File("/cache");

    public Environment() {}

    public static File getExternalStorageDirectory() {
        return EXTERNAL_STORAGE;
    }

    public static File getExternalStoragePublicDirectory(String type) {
        return new File(EXTERNAL_STORAGE, type);
    }

    public static String getExternalStorageState() {
        return MEDIA_MOUNTED;
    }

    public static String getExternalStorageState(File path) {
        return MEDIA_MOUNTED;
    }

    public static File getDataDirectory() {
        return DATA_DIRECTORY;
    }

    public static File getDownloadCacheDirectory() {
        return DOWNLOAD_CACHE_DIRECTORY;
    }

    public static boolean isExternalStorageRemovable() {
        return false;
    }

    public static boolean isExternalStorageEmulated() {
        return true;
    }

    public static boolean isExternalStorageEmulated(File path) {
        return true;
    }

    public static java.io.File getRootDirectory() { return null; }
    public static boolean isExternalStorageLegacy() { return false; }
    public static boolean isExternalStorageRemovable(java.io.File p0) { return false; }
}
