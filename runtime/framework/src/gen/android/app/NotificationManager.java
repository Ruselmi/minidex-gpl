package android.app;

import android.service.notification.StatusBarNotification;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;

public class NotificationManager {
    public static final int IMPORTANCE_UNSPECIFIED = -1000;
    public static final int IMPORTANCE_NONE = 0;
    public static final int IMPORTANCE_MIN = 1;
    public static final int IMPORTANCE_LOW = 2;
    public static final int IMPORTANCE_DEFAULT = 3;
    public static final int IMPORTANCE_HIGH = 4;
    public static final int IMPORTANCE_MAX = 5;

    public static final int INTERRUPTION_FILTER_ALL = 1;
    public static final int INTERRUPTION_FILTER_PRIORITY = 2;
    public static final int INTERRUPTION_FILTER_NONE = 3;
    public static final int INTERRUPTION_FILTER_ALARMS = 4;

    private final HashMap<String, NotificationChannel> channels = new HashMap<String, NotificationChannel>();
    private final HashMap<String, StatusBarNotification> notifications = new HashMap<String, StatusBarNotification>();
    private final ArrayList<StatusBarNotification> activeOrder = new ArrayList<StatusBarNotification>();
    private String packageName = "minidex.app";
    private boolean notificationsEnabled = true;
    private int interruptionFilter = INTERRUPTION_FILTER_ALL;
    private int currentImportance = IMPORTANCE_DEFAULT;

    public NotificationManager() {}

    public NotificationManager(String packageName) {
        this.packageName = packageName;
    }

    public boolean areNotificationsEnabled() {
        return notificationsEnabled;
    }

    public void setNotificationsEnabled(boolean enabled) {
        notificationsEnabled = enabled;
    }

    public void notify(int id, Notification notification) {
        notify(null, id, notification);
    }

    public void notify(String tag, int id, Notification notification) {
        if (notification == null) {
            cancel(tag, id);
            return;
        }
        String key = key(tag, id);
        StatusBarNotification sbn = new StatusBarNotification(packageName, id, tag, notification);
        StatusBarNotification previous = notifications.put(key, sbn);
        if (previous == null) {
            activeOrder.add(sbn);
        } else {
            activeOrder.set(activeOrder.indexOf(previous), sbn);
        }
    }

    public void cancel(int id) {
        cancel(null, id);
    }

    public void cancel(String tag, int id) {
        StatusBarNotification removed = notifications.remove(key(tag, id));
        if (removed != null) {
            activeOrder.remove(removed);
        }
    }

    public void cancelAll() {
        notifications.clear();
        activeOrder.clear();
    }

    public void createNotificationChannel(NotificationChannel channel) {
        if (channel != null && channel.getId() != null) {
            channels.put(channel.getId(), channel);
        }
    }

    public void createNotificationChannels(List<NotificationChannel> channels) {
        if (channels != null) {
            for (NotificationChannel channel : channels) {
                createNotificationChannel(channel);
            }
        }
    }

    public NotificationChannel getNotificationChannel(String channelId) {
        return channelId != null ? channels.get(channelId) : null;
    }

    public List<NotificationChannel> getNotificationChannels() {
        return new ArrayList<NotificationChannel>(channels.values());
    }

    public void deleteNotificationChannel(String channelId) {
        if (channelId != null) {
            channels.remove(channelId);
        }
    }

    public void deleteAllNotificationChannels() {
        channels.clear();
    }

    public StatusBarNotification[] getActiveNotifications() {
        StatusBarNotification[] out = new StatusBarNotification[activeOrder.size()];
        for (int i = 0; i < out.length; i++) {
            out[i] = activeOrder.get(i);
        }
        return out;
    }

    public int getActiveNotificationCount() {
        return activeOrder.size();
    }

    public int getImportance() {
        return currentImportance;
    }

    public boolean areNotificationsPaused() {
        return interruptionFilter == INTERRUPTION_FILTER_NONE;
    }

    public int getCurrentInterruptionFilter() {
        return interruptionFilter;
    }

    public void setInterruptionFilter(int interruptionFilter) {
        this.interruptionFilter = interruptionFilter;
    }

    private String key(String tag, int id) {
        return (tag != null ? tag : "") + ":" + id;
    }
}
