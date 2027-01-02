package android.service.notification;

import android.app.Notification;

public class StatusBarNotification {
    private final String packageName;
    private final String tag;
    private final int id;
    private final Notification notification;
    private final long postTime;
    private final int userId;

    public StatusBarNotification(String packageName, int id, String tag, Notification notification) {
        this.packageName = packageName;
        this.tag = tag;
        this.id = id;
        this.notification = notification;
        this.postTime = System.currentTimeMillis();
        this.userId = 0;
    }

    public String getPackageName() {
        return packageName;
    }

    public String getTag() {
        return tag;
    }

    public int getId() {
        return id;
    }

    public Notification getNotification() {
        return notification;
    }

    public long getPostTime() {
        return postTime;
    }

    public int getUserId() {
        return userId;
    }

    public boolean isOngoing() {
        return notification != null && (notification.flags & Notification.FLAG_ONGOING_EVENT) != 0;
    }

    public boolean isClearable() {
        return !isOngoing();
    }
}
