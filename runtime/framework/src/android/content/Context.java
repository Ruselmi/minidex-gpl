package android.content;

import android.content.res.Resources;

import java.util.HashMap;

public class Context {
    public static final String LAYOUT_INFLATER_SERVICE = "layout_inflater";
    public static final String INPUT_METHOD_SERVICE = "input_method";
    public static final String CONNECTIVITY_SERVICE = "connectivity";
    public static final String WINDOW_SERVICE = "window";
    public static final String DISPLAY_SERVICE = "display";
    public static final String VIBRATOR_SERVICE = "vibrator";
    public static final String TELEPHONY_SERVICE = "phone";
    public static final String LOCATION_SERVICE = "location";
    public static final String VIBRATOR_MANAGER_SERVICE = "vibrator_manager";
    public static final String WIFI_SERVICE = "wifi";
    public static final String NOTIFICATION_SERVICE = "notification";
    public static final String ACTIVITY_SERVICE = "activity";
    public static final String POWER_SERVICE = "power";
    public static final String AUDIO_SERVICE = "audio";
    public static final String CLIPBOARD_SERVICE = "clipboard";
    public static final String SENSOR_SERVICE = "sensor";
    public static final String ALARM_SERVICE = "alarm";
    public static final String CAMERA_SERVICE = "camera";
    public static final String MEDIA_ROUTER_SERVICE = "media_router";
    public static final String DOWNLOAD_SERVICE = "download";
    public static final String NFC_SERVICE = "nfc";
    public static final String BLUETOOTH_SERVICE = "bluetooth";
    public static final String USB_SERVICE = "usb";
    public static final String KEYGUARD_SERVICE = "keyguard";
    public static final String SEARCH_SERVICE = "search";
    public static final int MODE_PRIVATE = 0;
    public static final int MODE_WORLD_READABLE = 1;
    public static final int MODE_WORLD_WRITEABLE = 2;
    public static final int MODE_MULTI_PROCESS = 4;

    private String packageName = "minidex.app";
    private HashMap<String, SharedPreferences> sharedPreferences;
    private android.content.pm.PackageManager packageManager;
    private android.content.res.AssetManager assetManager;
    private HashMap<String, Object> systemServices;

    public Context() {}

    public android.content.pm.PackageManager getPackageManager() {
        if (packageManager == null) {
            packageManager = new android.content.pm.PackageManager();
        }
        return packageManager;
    }

    public android.content.pm.ApplicationInfo getApplicationInfo() {
        return new android.content.pm.ApplicationInfo(packageName);
    }

    public int checkSelfPermission(String permission) {
        return android.content.pm.PackageManager.PERMISSION_GRANTED;
    }

    public int checkCallingOrSelfPermission(String permission) {
        return android.content.pm.PackageManager.PERMISSION_GRANTED;
    }

    public int checkPermission(String permission, int pid, int uid) {
        return android.content.pm.PackageManager.PERMISSION_GRANTED;
    }

    public java.io.File getFilesDir() {
        return new java.io.File("/data/data/" + packageName + "/files");
    }

    public java.io.File getCacheDir() {
        return new java.io.File("/data/data/" + packageName + "/cache");
    }

    public String getPackageName() {
        return packageName;
    }

    public Context getApplicationContext() {
        return this;
    }

    public String getString(int resId) {
        return "";
    }

    public String getString(int resId, Object... formatArgs) {
        return "";
    }

    public CharSequence getText(int resId) {
        return "";
    }

    public Resources getResources() {
        return new Resources();
    }

    public Object getSystemService(String name) {
        if (name == null) {
            return null;
        }
        if (systemServices == null) {
            systemServices = new HashMap<String, Object>();
        }
        Object service = systemServices.get(name);
        if (service != null) {
            return service;
        }
        if (name.equals(LAYOUT_INFLATER_SERVICE)) {
            service = android.view.LayoutInflater.from(this);
        } else if (name.equals(INPUT_METHOD_SERVICE)) {
            service = new android.view.inputmethod.InputMethodManager();
        } else if (name.equals(WINDOW_SERVICE)) {
            service = new android.view.WindowManagerImpl();
        } else if (name.equals(ACTIVITY_SERVICE)) {
            service = new android.app.ActivityManager();
        } else if (name.equals(NOTIFICATION_SERVICE)) {
            service = new android.app.NotificationManager(packageName);
        } else if (name.equals(VIBRATOR_SERVICE)) {
            service = new android.os.Vibrator();
        } else if (name.equals(VIBRATOR_MANAGER_SERVICE)) {
            service = new android.os.VibratorManager();
        } else if (name.equals(CONNECTIVITY_SERVICE)) {
            service = new android.net.ConnectivityManager();
        } else if (name.equals(TELEPHONY_SERVICE)) {
            service = new android.telephony.TelephonyManager();
        } else if (name.equals(LOCATION_SERVICE)) {
            service = new android.location.LocationManager();
        } else if (name.equals(SENSOR_SERVICE)) {
            service = new android.hardware.SensorManager();
        } else if (name.equals(AUDIO_SERVICE)) {
            service = new android.media.AudioManager();
        } else if (name.equals(WIFI_SERVICE)) {
            service = new android.net.wifi.WifiManager();
        } else if (name.equals(DISPLAY_SERVICE)) {
            service = new android.hardware.display.DisplayManager();
        } else if (name.equals(CLIPBOARD_SERVICE)) {
            service = new android.content.ClipboardManager();
        } else if (name.equals(ALARM_SERVICE)) {
            service = new android.app.AlarmManager();
        } else if (name.equals(KEYGUARD_SERVICE)) {
            service = new android.app.KeyguardManager();
        } else if (name.equals(NFC_SERVICE)) {
            service = new android.nfc.NfcManager();
        } else if (name.equals(BLUETOOTH_SERVICE)) {
            service = new android.bluetooth.BluetoothManager();
        } else if (name.equals(CAMERA_SERVICE)) {
            service = new android.hardware.camera2.CameraManager();
        } else if (name.equals(DOWNLOAD_SERVICE)) {
            service = new android.app.DownloadManager();
        }
        if (service != null) {
            systemServices.put(name, service);
        }
        return service;
    }

    public ContentResolver getContentResolver() {
        return new ContentResolver(this);
    }

    public Intent registerReceiver(BroadcastReceiver receiver, IntentFilter filter) {
        return null;
    }

    public void unregisterReceiver(BroadcastReceiver receiver) {}

    public void sendBroadcast(Intent intent) {}

    public SharedPreferences getSharedPreferences(String name, int mode) {
        if (sharedPreferences == null) {
            sharedPreferences = new HashMap<String, SharedPreferences>();
        }
        String key = name != null ? name : "default";
        SharedPreferences prefs = sharedPreferences.get(key);
        if (prefs == null) {
            prefs = new SharedPreferencesImpl();
            sharedPreferences.put(key, prefs);
        }
        return prefs;
    }

    public android.content.res.TypedArray obtainStyledAttributes(android.util.AttributeSet set, int[] attrs) {
        return new android.content.res.TypedArray();
    }

    public android.content.res.TypedArray obtainStyledAttributes(
            android.util.AttributeSet set, int[] attrs, int defStyleAttr, int defStyleRes) {
        return new android.content.res.TypedArray();
    }

    public android.content.res.TypedArray obtainStyledAttributes(int resid, int[] attrs) {
        return new android.content.res.TypedArray(new int[attrs == null ? 0 : attrs.length], true);
    }

    public android.content.res.TypedArray obtainStyledAttributes(int[] attrs) {
        return new android.content.res.TypedArray(new int[attrs == null ? 0 : attrs.length], true);
    }

    public android.content.res.Resources.Theme getTheme() {
        return new android.content.res.Resources.Theme();
    }

    public void setTheme(int resid) {}

    public void startActivity(Intent intent) {}

    public void startActivity(Intent intent, android.os.Bundle options) {}

    public void startActivities(Intent[] intents, android.os.Bundle options) {}

    public ClassLoader getClassLoader() {
        return null;
    }

    public Object getSystemService(Class<?> serviceClass) {
        String name = getSystemServiceName(serviceClass);
        return name != null ? getSystemService(name) : null;
    }

    public String getSystemServiceName(Class<?> serviceClass) {
        if (serviceClass == null) {
            return null;
        }
        if (serviceClass == android.hardware.SensorManager.class) {
            return SENSOR_SERVICE;
        }
        if (serviceClass == android.app.NotificationManager.class) {
            return NOTIFICATION_SERVICE;
        }
        if (serviceClass == android.media.AudioManager.class) {
            return AUDIO_SERVICE;
        }
        if (serviceClass == android.os.Vibrator.class) {
            return VIBRATOR_SERVICE;
        }
        if (serviceClass == android.os.VibratorManager.class) {
            return VIBRATOR_MANAGER_SERVICE;
        }
        if (serviceClass == android.view.LayoutInflater.class) {
            return LAYOUT_INFLATER_SERVICE;
        }
        if (serviceClass == android.view.WindowManager.class) {
            return WINDOW_SERVICE;
        }
        if (serviceClass == android.app.ActivityManager.class) {
            return ACTIVITY_SERVICE;
        }
        if (serviceClass == android.net.ConnectivityManager.class) {
            return CONNECTIVITY_SERVICE;
        }
        if (serviceClass == android.net.wifi.WifiManager.class) {
            return WIFI_SERVICE;
        }
        if (serviceClass == android.location.LocationManager.class) {
            return LOCATION_SERVICE;
        }
        if (serviceClass == android.hardware.display.DisplayManager.class) {
            return DISPLAY_SERVICE;
        }
        if (serviceClass == android.content.ClipboardManager.class) {
            return CLIPBOARD_SERVICE;
        }
        return null;
    }

    public java.io.File getDatabasePath(String name) {
        return new java.io.File("/data/data/" + packageName + "/databases/" + name);
    }

    public boolean isRestricted() {
        return false;
    }

    public android.content.res.AssetManager getAssets() {
        if (assetManager == null) {
            assetManager = new android.content.res.AssetManager();
        }
        return assetManager;
    }

    public boolean bindService(Intent service, ServiceConnection conn, int flags) {
        return false;
    }

    public boolean bindService(Intent service, int flags, java.util.concurrent.Executor executor, ServiceConnection conn) {
        return false;
    }

    public void unbindService(ServiceConnection conn) {}

    public java.io.File getDir(String name, int mode) {
        return new java.io.File("/data/data/" + packageName + "/app_" + name);
    }

    public Context createPackageContext(String packageName, int flags) {
        Context c = new Context();
        if (packageName != null) {
            c.setPackageName(packageName);
        }
        return c;
    }

    void setPackageName(String packageName) {
        this.packageName = packageName;
    }

    public android.os.Looper getMainLooper() {
        return android.os.Looper.getMainLooper();
    }

    public boolean deleteDatabase(String name) {
        return false;
    }

    public boolean deleteFile(String name) {
        return false;
    }

    public java.io.File getCodeCacheDir() {
        return new java.io.File("/data/data/" + packageName + "/code_cache");
    }

    public java.io.File getNoBackupFilesDir() {
        return new java.io.File("/data/data/" + packageName + "/no_backup");
    }

    public java.io.File getDataDir() {
        return new java.io.File("/data/data/" + packageName);
    }

    public java.io.FileOutputStream openFileOutput(String name, int mode) {
        return null;
    }

    public java.io.FileInputStream openFileInput(String name) {
        return null;
    }

    public Context createConfigurationContext(android.content.res.Configuration overrideConfiguration) {
        return this;
    }

    public android.content.ComponentName startService(Intent service) {
        return null;
    }

    public android.content.ComponentName startForegroundService(Intent service) {
        return null;
    }

    public java.util.concurrent.Executor getMainExecutor() {
        return new java.util.concurrent.Executor() {
            public void execute(Runnable command) {
                if (command != null) {
                    command.run();
                }
            }
        };
    }

    public Context createDeviceProtectedStorageContext() {
        return this;
    }

    public boolean isDeviceProtectedStorage() {
        return false;
    }

    public String getOpPackageName() {
        return packageName;
    }

    public java.io.File[] getExternalCacheDirs() {
        return new java.io.File[0];
    }

    public java.io.File[] getExternalFilesDirs(String type) {
        return new java.io.File[0];
    }

    public java.io.File[] getObbDirs() {
        return new java.io.File[0];
    }

    public java.io.File[] getExternalMediaDirs() {
        return new java.io.File[0];
    }

    public android.graphics.drawable.Drawable getDrawable(int id) {
        return new android.graphics.drawable.ColorDrawable(0xff000000);
    }

    public int getColor(int id) {
        return 0xff000000;
    }

    public Intent registerReceiver(
            BroadcastReceiver receiver, IntentFilter filter, int flags) {
        return null;
    }

    public Intent registerReceiver(
            BroadcastReceiver receiver, IntentFilter filter, String broadcastPermission,
            android.os.Handler scheduler) {
        return null;
    }

    public Intent registerReceiver(
            BroadcastReceiver receiver, IntentFilter filter, String broadcastPermission,
            android.os.Handler scheduler, int flags) {
        return null;
    }

    public void registerComponentCallbacks(ComponentCallbacks callback) {}

    public void unregisterComponentCallbacks(ComponentCallbacks callback) {}
}
