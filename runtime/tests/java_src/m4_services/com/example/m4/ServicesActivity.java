package com.example.m4;

import android.app.Activity;
import android.app.ActivityManager;
import android.content.ComponentName;
import android.content.Intent;
import android.content.pm.ApplicationInfo;
import android.content.pm.ConfigurationInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.graphics.Point;
import android.os.Bundle;
import android.util.DisplayMetrics;
import android.util.Log;
import android.view.Display;
import android.view.WindowManager;

import java.util.List;

public class ServicesActivity extends Activity {
    private static final String TAG = "M4";

    @Override
    public void onCreate(Bundle savedInstanceState) {
        super.onCreate(savedInstanceState);
        String pkg = getPackageName();
        PackageManager pm = getPackageManager();

        PackageInfo info = null;
        String nfe = "none";
        try {
            info = pm.getPackageInfo(pkg, 0);
        } catch (Exception e) {
            nfe = "launch-failed";
        }
        Log.i(TAG, "pkg=" + info.packageName + " vc=" + info.versionCode + " vn=" + info.versionName
                + " long=" + info.longVersionCode + " min=" + info.minSdkVersion
                + " target=" + info.targetSdkVersion);
        Log.i(TAG, "app=" + info.applicationInfo.packageName + " name=" + info.applicationInfo.name
                + " label=" + info.applicationInfo.nonLocalizedLabel
                + " t=" + info.applicationInfo.targetSdkVersion);
        Log.i(TAG, "acts=" + info.activities.length + " a0=" + info.activities[0].name
                + " a1=" + info.activities[1].name + " svc=" + info.services.length
                + " rcv=" + info.receivers.length);

        PackageInfo flagged = pm.getPackageInfo(pkg, PackageManager.PackageInfoFlags.of(0));
        Log.i(TAG, "flags=" + flagged.packageName + " " + flagged.versionName);

        ApplicationInfo ai = pm.getApplicationInfo(pkg, 0);
        Log.i(TAG, "ai=" + ai.packageName + " " + ai.versionCode + " " + ai.versionName + " "
                + ai.enabled + " " + ai.processName);

        CharSequence label = pm.getApplicationLabel(ai);
        Log.i(TAG, "label=" + label);

        Intent launch = pm.getLaunchIntentForPackage(pkg);
        ComponentName cn = launch.getComponent();
        Log.i(TAG, "launch=" + cn.flattenToString() + " " + launch.getAction() + " "
                + launch.hasCategory("android.intent.category.LAUNCHER") + " " + launch.getFlags());
        Log.i(TAG, "nolaunch=" + (pm.getLaunchIntentForPackage("com.example.other") == null));
        Log.i(TAG, "feat=" + pm.hasSystemFeature("android.hardware.touchscreen") + " "
                + pm.hasSystemFeature("android.hardware.camera") + " "
                + pm.hasSystemFeature("android.hardware.nfc"));

        try {
            pm.getPackageInfo("com.example.other", 0);
        } catch (Exception e) {
            nfe = (e instanceof PackageManager.NameNotFoundException ? "nfe:" : "other:")
                    + e.getMessage();
        }
        String nfe2 = "none";
        try {
            pm.getApplicationInfo("com.example.other", 0);
        } catch (Exception e) {
            nfe2 = (e instanceof PackageManager.NameNotFoundException ? "nfe:" : "other:")
                    + e.getMessage();
        }
        Log.i(TAG, "nfe=" + nfe + " nfe2=" + nfe2);

        ActivityManager am = (ActivityManager) getSystemService(ACTIVITY_SERVICE);
        Log.i(TAG, "lowram=" + am.isLowRamDevice());
        ActivityManager.MemoryInfo mi = new ActivityManager.MemoryInfo();
        am.getMemoryInfo(mi);
        Log.i(TAG, "mem=" + mi.totalMem + "/" + mi.availMem + "/" + mi.threshold + "/"
                + mi.lowMemory);
        List procs = am.getRunningAppProcesses();
        ActivityManager.RunningAppProcessInfo proc =
                (ActivityManager.RunningAppProcessInfo) procs.get(0);
        Log.i(TAG, "procs=" + procs.size() + " " + proc.processName + " imp=" + proc.importance
                + " pkgs=" + proc.pkgList.length);
        ConfigurationInfo cfg = am.getDeviceConfigurationInfo();
        Log.i(TAG, "cfg=" + cfg.reqGlEsVersion + " " + cfg.reqTouchScreen + " "
                + cfg.reqKeyboardType + " " + cfg.reqNavigation);

        WindowManager wm = (WindowManager) getSystemService(WINDOW_SERVICE);
        Display display = wm.getDefaultDisplay();
        DisplayMetrics dm = new DisplayMetrics();
        display.getMetrics(dm);
        Log.i(TAG, "metrics=" + dm.widthPixels + "x" + dm.heightPixels + " d=" + dm.density
                + " dpi=" + dm.densityDpi + " xdpi=" + dm.xdpi + " ydpi=" + dm.ydpi
                + " sc=" + dm.scaledDensity);
        DisplayMetrics real = new DisplayMetrics();
        display.getRealMetrics(real);
        Log.i(TAG, "real=" + real.widthPixels + "x" + real.heightPixels);
        Log.i(TAG, "size=" + display.getWidth() + "x" + display.getHeight());
        Point point = new Point();
        display.getRealSize(point);
        Log.i(TAG, "point=" + point.x + "x" + point.y);
    }
}
