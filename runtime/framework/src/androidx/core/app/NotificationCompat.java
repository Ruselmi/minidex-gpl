package androidx.core.app;

import android.app.Notification;
import android.app.PendingIntent;
import android.content.Context;
import android.graphics.Bitmap;
import android.net.Uri;
import android.os.Bundle;

public class NotificationCompat {
    public static final int PRIORITY_DEFAULT = 0;
    public static final int PRIORITY_LOW = -1;
    public static final int PRIORITY_MIN = -2;
    public static final int PRIORITY_HIGH = 1;
    public static final int PRIORITY_MAX = 2;

    public static final int DEFAULT_ALL = ~0;
    public static final int DEFAULT_SOUND = 1;
    public static final int DEFAULT_VIBRATE = 2;
    public static final int DEFAULT_LIGHTS = 4;

    public static final int VISIBILITY_PUBLIC = 1;
    public static final int VISIBILITY_PRIVATE = 0;
    public static final int VISIBILITY_SECRET = -1;

    public static final String CATEGORY_CALL = "call";
    public static final String CATEGORY_MESSAGE = "msg";
    public static final String CATEGORY_EMAIL = "email";
    public static final String CATEGORY_EVENT = "event";
    public static final String CATEGORY_PROMO = "promo";
    public static final String CATEGORY_ALARM = "alarm";
    public static final String CATEGORY_PROGRESS = "progress";
    public static final String CATEGORY_SOCIAL = "social";
    public static final String CATEGORY_ERROR = "err";
    public static final String CATEGORY_TRANSPORT = "transport";
    public static final String CATEGORY_SYSTEM = "sys";
    public static final String CATEGORY_SERVICE = "service";
    public static final String CATEGORY_RECOMMENDATION = "recommendation";
    public static final String CATEGORY_STATUS = "status";

    public static final int BADGE_ICON_NONE = 0;
    public static final int BADGE_ICON_SMALL = 1;
    public static final int BADGE_ICON_LARGE = 2;

    private NotificationCompat() {}

    public static String getChannelId(Notification notification) {
        return notification != null ? notification.getChannelId() : null;
    }

    public static String getGroup(Notification notification) {
        return notification != null ? notification.getGroup() : null;
    }

    public static boolean isGroupSummary(Notification notification) {
        return notification != null && (notification.flags & Notification.FLAG_GROUP_SUMMARY) != 0;
    }

    public static class Builder {
        private final android.app.Notification.Builder builder;
        private final String channelId;
        private CharSequence contentTitle;
        private CharSequence contentText;
        private int smallIcon;
        private int priority;
        private int defaults;
        private boolean autoCancel;
        private boolean ongoing;
        private boolean onlyAlertOnce;
        private boolean groupSummary;
        private boolean showWhen = true;
        private long when;
        private String group;
        private String category;
        private int visibility = VISIBILITY_PRIVATE;
        private int number;
        private int progressMax;
        private int progress;
        private boolean progressIndeterminate;
        private PendingIntent contentIntent;
        private PendingIntent deleteIntent;
        private Uri sound;
        private long[] vibrate;
        private Bitmap largeIcon;
        private CharSequence subText;
        private CharSequence ticker;
        private int color;
        private boolean colorized;
        private boolean localOnly;
        private Bundle extras = new Bundle();
        private Style style;
        private final java.util.ArrayList<Notification.Action> actions =
                new java.util.ArrayList<Notification.Action>();
        private Notification publicVersion;

        public Builder(Context context) {
            this(context, null);
        }

        public Builder(Context context, String channelId) {
            this.channelId = channelId;
            this.builder = new android.app.Notification.Builder(context, channelId);
        }

        public Builder setSmallIcon(int icon) {
            smallIcon = icon;
            return this;
        }

        public Builder setSmallIcon(int icon, int level) {
            smallIcon = icon;
            return this;
        }

        public Builder setContentTitle(CharSequence title) {
            contentTitle = title;
            return this;
        }

        public Builder setContentText(CharSequence text) {
            contentText = text;
            return this;
        }

        public Builder setContentInfo(CharSequence info) {
            return this;
        }

        public Builder setSubText(CharSequence text) {
            subText = text;
            return this;
        }

        public Builder setTicker(CharSequence tickerText) {
            ticker = tickerText;
            return this;
        }

        public Builder setLargeIcon(Bitmap icon) {
            largeIcon = icon;
            return this;
        }

        public Builder setWhen(long when) {
            this.when = when;
            return this;
        }

        public Builder setShowWhen(boolean show) {
            showWhen = show;
            return this;
        }

        public Builder setPriority(int pri) {
            priority = pri;
            return this;
        }

        public Builder setDefaults(int defaults) {
            this.defaults = defaults;
            return this;
        }

        public Builder setAutoCancel(boolean autoCancel) {
            this.autoCancel = autoCancel;
            return this;
        }

        public Builder setOngoing(boolean ongoing) {
            this.ongoing = ongoing;
            return this;
        }

        public Builder setOnlyAlertOnce(boolean onlyAlertOnce) {
            this.onlyAlertOnce = onlyAlertOnce;
            return this;
        }

        public Builder setGroup(String groupKey) {
            group = groupKey;
            return this;
        }

        public Builder setGroupSummary(boolean isGroupSummary) {
            groupSummary = isGroupSummary;
            return this;
        }

        public Builder setCategory(String category) {
            this.category = category;
            return this;
        }

        public Builder setVisibility(int visibility) {
            this.visibility = visibility;
            return this;
        }

        public Builder setNumber(int number) {
            this.number = number;
            return this;
        }

        public Builder setProgress(int max, int progress, boolean indeterminate) {
            progressMax = max;
            this.progress = progress;
            progressIndeterminate = indeterminate;
            return this;
        }

        public Builder setContentIntent(PendingIntent intent) {
            contentIntent = intent;
            return this;
        }

        public Builder setDeleteIntent(PendingIntent intent) {
            deleteIntent = intent;
            return this;
        }

        public Builder setSound(Uri sound) {
            this.sound = sound;
            return this;
        }

        public Builder setVibrate(long[] pattern) {
            vibrate = pattern;
            return this;
        }

        public Builder setColor(int argb) {
            color = argb;
            return this;
        }

        public Builder setColorized(boolean colorize) {
            colorized = colorize;
            return this;
        }

        public Builder setLocalOnly(boolean localOnly) {
            this.localOnly = localOnly;
            return this;
        }

        public Builder setSilent(boolean silent) {
            return this;
        }

        public Builder setChannelId(String channelId) {
            return this;
        }

        public Builder setExtras(Bundle extras) {
            if (extras != null) {
                this.extras = extras;
            }
            return this;
        }

        public Builder addExtras(Bundle extras) {
            if (extras != null) {
                this.extras.putAll(extras);
            }
            return this;
        }

        public Bundle getExtras() {
            return extras;
        }

        public Builder setPublicVersion(Notification n) {
            publicVersion = n;
            return this;
        }

        public Builder addAction(Notification.Action action) {
            if (action != null) {
                actions.add(action);
            }
            return this;
        }

        public Builder addAction(int icon, CharSequence title, PendingIntent intent) {
            actions.add(new Notification.Action(icon, title, intent));
            return this;
        }

        public Builder setStyle(Style style) {
            this.style = style;
            return this;
        }

        public Notification build() {
            android.app.Notification.Builder b = new android.app.Notification.Builder(null, channelId);
            if (smallIcon != 0) {
                b.setSmallIcon(smallIcon);
            }
            b.setContentTitle(contentTitle);
            b.setContentText(contentText);
            b.setSubText(subText);
            b.setTicker(ticker);
            b.setLargeIcon(largeIcon);
            b.setWhen(when);
            b.setShowWhen(showWhen);
            b.setPriority(priority);
            b.setDefaults(defaults);
            b.setAutoCancel(autoCancel);
            b.setOngoing(ongoing);
            b.setOnlyAlertOnce(onlyAlertOnce);
            b.setGroup(group);
            b.setGroupSummary(groupSummary);
            b.setCategory(category);
            b.setVisibility(visibility);
            b.setNumber(number);
            b.setProgress(progressMax, progress, progressIndeterminate);
            b.setContentIntent(contentIntent);
            b.setDeleteIntent(deleteIntent);
            b.setSound(sound);
            b.setVibrate(vibrate);
            b.setColor(color);
            b.setColorized(colorized);
            b.setLocalOnly(localOnly);
            b.setExtras(extras);
            b.setPublicVersion(publicVersion);
            for (int i = 0; i < actions.size(); i++) {
                b.addAction(actions.get(i));
            }
            if (style != null) {
                style.apply(b);
            }
            return b.build();
        }
    }

    public static abstract class Style {
        CharSequence mBigContentTitle;
        CharSequence mSummaryText;

        public void setBuilder(Builder builder) {}

        void apply(android.app.Notification.Builder builder) {}

        protected void internalSetBigContentTitle(CharSequence title) {
            mBigContentTitle = title;
        }

        protected void internalSetSummaryText(CharSequence cs) {
            mSummaryText = cs;
        }
    }

    public static class BigTextStyle extends Style {
        private CharSequence mBigText;

        public BigTextStyle() {}

        public BigTextStyle(Builder builder) {
            setBuilder(builder);
        }

        public BigTextStyle bigText(CharSequence cs) {
            mBigText = cs;
            return this;
        }

        public BigTextStyle setBigContentTitle(CharSequence title) {
            internalSetBigContentTitle(title);
            return this;
        }

        public BigTextStyle setSummaryText(CharSequence cs) {
            internalSetSummaryText(cs);
            return this;
        }
    }

    public static class InboxStyle extends Style {
        private final java.util.ArrayList<CharSequence> mTexts = new java.util.ArrayList<CharSequence>();

        public InboxStyle() {}

        public InboxStyle(Builder builder) {
            setBuilder(builder);
        }

        public InboxStyle addLine(CharSequence cs) {
            mTexts.add(cs);
            return this;
        }

        public InboxStyle setBigContentTitle(CharSequence title) {
            internalSetBigContentTitle(title);
            return this;
        }

        public InboxStyle setSummaryText(CharSequence cs) {
            internalSetSummaryText(cs);
            return this;
        }
    }
}
