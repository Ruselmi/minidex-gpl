package android.content.pm;

public class ActivityInfo extends ComponentInfo {
    public static final int SCREEN_ORIENTATION_UNSPECIFIED = -1;

    public int theme;
    public int launchMode;
    public int screenOrientation = SCREEN_ORIENTATION_UNSPECIFIED;
    public int configChanges;
    public int softInputMode;
    public String taskAffinity;
    public String parentActivityName;
    public int flags;

    public ActivityInfo() {}
}
