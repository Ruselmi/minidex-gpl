package android.app;

import android.media.AudioAttributes;
import android.net.Uri;

public class NotificationChannel {
    public static final int IMPORTANCE_UNSPECIFIED = -1000;
    public static final int IMPORTANCE_NONE = 0;
    public static final int IMPORTANCE_MIN = 1;
    public static final int IMPORTANCE_LOW = 2;
    public static final int IMPORTANCE_DEFAULT = 3;
    public static final int IMPORTANCE_HIGH = 4;
    public static final int IMPORTANCE_MAX = 5;

    private final String id;
    private CharSequence name;
    private final int importance;
    private String description;
    private String group;
    private Uri sound;
    private AudioAttributes audioAttributes;
    private boolean showBadge = true;
    private boolean bypassDnd;
    private boolean lightsEnabled;
    private int lightColor;
    private boolean vibrationEnabled;
    private long[] vibrationPattern;
    private int lockscreenVisibility = Notification.VISIBILITY_PUBLIC;

    public NotificationChannel(String id, CharSequence name, int importance) {
        this.id = id;
        this.name = name;
        this.importance = importance;
    }

    public String getId() {
        return id;
    }

    public CharSequence getName() {
        return name;
    }

    public void setName(CharSequence name) {
        this.name = name;
    }

    public int getImportance() {
        return importance;
    }

    public String getDescription() {
        return description;
    }

    public void setDescription(String description) {
        this.description = description;
    }

    public String getGroup() {
        return group;
    }

    public void setGroup(String groupId) {
        this.group = groupId;
    }

    public Uri getSound() {
        return sound;
    }

    public void setSound(Uri sound, AudioAttributes audioAttributes) {
        this.sound = sound;
        this.audioAttributes = audioAttributes;
    }

    public AudioAttributes getAudioAttributes() {
        return audioAttributes;
    }

    public void setShowBadge(boolean showBadge) {
        this.showBadge = showBadge;
    }

    public boolean canShowBadge() {
        return showBadge;
    }

    public void setBypassDnd(boolean bypassDnd) {
        this.bypassDnd = bypassDnd;
    }

    public boolean canBypassDnd() {
        return bypassDnd;
    }

    public void enableLights(boolean lights) {
        lightsEnabled = lights;
    }

    public boolean shouldShowLights() {
        return lightsEnabled;
    }

    public void setLightColor(int argb) {
        lightColor = argb;
    }

    public int getLightColor() {
        return lightColor;
    }

    public void enableVibration(boolean vibration) {
        vibrationEnabled = vibration;
    }

    public boolean shouldVibrate() {
        return vibrationEnabled;
    }

    public void setVibrationPattern(long[] vibrationPattern) {
        this.vibrationPattern = vibrationPattern;
    }

    public long[] getVibrationPattern() {
        return vibrationPattern;
    }

    public void setLockscreenVisibility(int lockscreenVisibility) {
        this.lockscreenVisibility = lockscreenVisibility;
    }

    public int getLockscreenVisibility() {
        return lockscreenVisibility;
    }
}
