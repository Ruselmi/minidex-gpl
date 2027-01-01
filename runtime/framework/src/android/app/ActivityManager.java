package android.app;

import android.content.pm.ConfigurationInfo;

import java.util.ArrayList;
import java.util.List;

public class ActivityManager {
    public static final int IMPORTANCE_FOREGROUND = 100;
    public static final int IMPORTANCE_FOREGROUND_SERVICE = 125;
    public static final int IMPORTANCE_VISIBLE = 200;
    public static final int IMPORTANCE_SERVICE = 300;
    public static final int IMPORTANCE_BACKGROUND = 400;
    public static final int IMPORTANCE_EMPTY = 500;
    public static final int IMPORTANCE_CACHED = 400;

    public ActivityManager() {}

    public static class MemoryInfo {
        public long totalMem;
        public long availMem;
        public long threshold;
        public boolean lowMemory;
        public boolean adm;
        public int oomAdj;

        public MemoryInfo() {}

        public void readFromParcel(android.os.Parcel source) {}

        public void writeToParcel(android.os.Parcel dest, int flags) {}
    }

    public static class RunningAppProcessInfo {
        public static final int IMPORTANCE_FOREGROUND = 100;
        public static final int IMPORTANCE_FOREGROUND_SERVICE = 125;
        public static final int IMPORTANCE_VISIBLE = 200;
        public static final int IMPORTANCE_SERVICE = 300;
        public static final int IMPORTANCE_BACKGROUND = 400;
        public static final int IMPORTANCE_EMPTY = 500;
        public static final int IMPORTANCE_CACHED = 400;
        public static final int REASON_UNKNOWN = 0;

        public String processName;
        public int pid;
        public int uid;
        public int importance;
        public int lru;
        public int importanceReasonCode;
        public int importanceReasonPid;
        public String[] pkgList;
        public String[] pkgDeps;

        public RunningAppProcessInfo() {
            this("minidex.app", 1, 10000);
        }

        public RunningAppProcessInfo(String pProcessName, int pPid, int pUid) {
            processName = pProcessName;
            pid = pPid;
            uid = pUid;
            importance = IMPORTANCE_FOREGROUND;
            pkgList = new String[] { pProcessName };
        }
    }

    public static class RunningTaskInfo {
        public int id;
        public int stackId;
        public int userId;
        public String description;
        public int numActivities;
        public long lastActiveTime;
        public android.content.ComponentName baseActivity;
        public android.content.ComponentName topActivity;

        public RunningTaskInfo() {}
    }

    public static class RecentTaskInfo {
        public int id;
        public int persistentId;
        public String description;

        public RecentTaskInfo() {}
    }

    public static void getMyMemoryState(RunningAppProcessInfo outState) {
        if (outState != null) {
            outState.importance = RunningAppProcessInfo.IMPORTANCE_FOREGROUND;
        }
    }

    public void getMemoryInfo(MemoryInfo outInfo) {
        if (outInfo != null) {
            outInfo.totalMem = 4294967296L;
            outInfo.availMem = 2147483648L;
            outInfo.threshold = 268435456L;
            outInfo.lowMemory = false;
        }
    }

    public int getMemoryClass() {
        return 512;
    }

    public int getLargeMemoryClass() {
        return 512;
    }

    public boolean isLowRamDevice() {
        return false;
    }

    public List getRunningAppProcesses() {
        ArrayList list = new ArrayList();
        list.add(new RunningAppProcessInfo());
        return list;
    }

    public List getRunningTasks(int maxNum) {
        ArrayList list = new ArrayList();
        RunningTaskInfo info = new RunningTaskInfo();
        info.id = 1;
        info.stackId = 1;
        info.description = "minidex.app";
        info.numActivities = 1;
        list.add(info);
        return list;
    }

    public List getHistoricalProcessExitReasons(String packageName, int pid, int maxNum) {
        return new ArrayList();
    }

    public ConfigurationInfo getDeviceConfigurationInfo() {
        return new ConfigurationInfo();
    }

    public boolean isBackgroundRestricted() {
        return false;
    }

    public void killBackgroundProcesses(String packageName) {}
}
