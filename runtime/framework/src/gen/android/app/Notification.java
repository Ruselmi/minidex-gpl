package android.app;

import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.drawable.Icon;
import android.media.AudioAttributes;
import android.net.Uri;
import android.os.Bundle;
import android.widget.RemoteViews;

public class Notification {
    public static final int FLAG_SHOW_LIGHTS = 1;
    public static final int FLAG_ONGOING_EVENT = 2;
    public static final int FLAG_INSISTENT = 4;
    public static final int FLAG_ONLY_ALERT_ONCE = 8;
    public static final int FLAG_AUTO_CANCEL = 16;
    public static final int FLAG_NO_CLEAR = 32;
    public static final int FLAG_FOREGROUND_SERVICE = 64;
    public static final int FLAG_HIGH_PRIORITY = 128;
    public static final int FLAG_LOCAL_ONLY = 256;
    public static final int FLAG_GROUP_SUMMARY = 512;

    public static final int DEFAULT_ALL = ~0;
    public static final int DEFAULT_SOUND = 1;
    public static final int DEFAULT_VIBRATE = 2;
    public static final int DEFAULT_LIGHTS = 4;

    public static final int PRIORITY_DEFAULT = 0;
    public static final int PRIORITY_LOW = -1;
    public static final int PRIORITY_MIN = -2;
    public static final int PRIORITY_HIGH = 1;
    public static final int PRIORITY_MAX = 2;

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
    public static final String CATEGORY_STOPWATCH = "stopwatch";
    public static final String CATEGORY_NAVIGATION = "navigation";
    public static final String CATEGORY_REMINDER = "reminder";
    public static final String CATEGORY_WORKOUT = "workout";
    public static final String CATEGORY_MISSED_CALL = "missed_call";
    public static final String CATEGORY_SELF_REMOVING = "self_removing";

    public static final int BUBBLE_ICON_TYPE_ICON = 0;

    public int flags;
    public int icon;
    public int iconLevel;
    public long when;
    public int number;
    public CharSequence tickerText;
    public CharSequence contentTitle;
    public CharSequence contentText;
    public CharSequence contentInfo;
    public CharSequence subText;
    public RemoteViews contentView;
    public RemoteViews bigContentView;
    public RemoteViews headsUpContentView;
    public Bundle extras = new Bundle();
    public int priority;
    public int defaults;
    public int color;
    public int visibility = VISIBILITY_PRIVATE;
    public String category;
    public String group;
    public String sortKey;
    public String channelId;
    public String shortcutId;
    public Uri sound;
    public AudioAttributes soundAttributes;
    public long[] vibrate;
    public int ledARGB;
    public int ledOnMS;
    public int ledOffMS;
    public boolean colorized;
    public boolean localOnly;
    public boolean ongoing;
    public boolean onlyAlertOnce;
    public boolean autoCancel;
    public boolean groupSummary;
    public boolean usesChronometer;
    public boolean chronometerCountDown;
    public boolean showWhen = true;
    public long timeoutAfter;
    public int progressMax;
    public int progress;
    public boolean progressIndeterminate;
    public Action[] actions = new Action[0];
    public Person[] people = new Person[0];
    public Style style;
    public int foregroundServiceBehavior;

    public Notification() {}

    public String getGroup() {
        return group;
    }

    public String getChannelId() {
        return channelId;
    }

    public int getPriority() {
        return priority;
    }

    public Bundle getExtras() {
        return extras;
    }

    public int getSmallIconResId() {
        return icon;
    }

    public int getActionCount() {
        return actions != null ? actions.length : 0;
    }

    public Action getAction(int index) {
        if (actions == null || index < 0 || index >= actions.length) {
            return null;
        }
        return actions[index];
    }

    public boolean isOngoing() {
        return ongoing || (flags & FLAG_ONGOING_EVENT) != 0;
    }

    public boolean isClearable() {
        return !isOngoing() && (flags & FLAG_NO_CLEAR) == 0;
    }

    public static class Action {
        public CharSequence title;
        public Icon icon;
        public PendingIntent actionIntent;
        public Bundle extras = new Bundle();

        public Action(int icon, CharSequence title, PendingIntent intent) {
            this.title = title;
            this.actionIntent = intent;
        }

        public Action(Icon icon, CharSequence title, PendingIntent intent) {
            this.icon = icon;
            this.title = title;
            this.actionIntent = intent;
        }

        public Action clone() {
            Action copy = new Action(icon, title, actionIntent);
            copy.extras = extras;
            return copy;
        }

        public static class Builder {
            private final Action action;

            public Builder(int icon, CharSequence title, PendingIntent intent) {
                action = new Action(icon, title, intent);
            }

            public Builder(Icon icon, CharSequence title, PendingIntent intent) {
                action = new Action(icon, title, intent);
            }

            public Builder addExtras(Bundle extras) {
                if (extras != null) {
                    action.extras.putAll(extras);
                }
                return this;
            }

            public Builder addRemoteInput(RemoteInput remoteInput) {
                return this;
            }

            public Builder setAllowGeneratedReplies(boolean allowGeneratedReplies) {
                return this;
            }

            public Builder setAuthenticationRequired(boolean authenticationRequired) {
                return this;
            }

            public Builder setContextual(boolean isContextual) {
                return this;
            }

            public Builder setSemanticAction(int semanticAction) {
                return this;
            }

            public Builder setShowsUserInterface(boolean showsUserInterface) {
                return this;
            }

            public Action build() {
                return action;
            }
        }
    }

    public static abstract class Style {
        protected CharSequence mBigContentTitle;
        protected CharSequence mSummaryText;
        protected Bundle mExtras = new Bundle();

        public Style() {}

        public void setBuilder(Builder builder) {}

        protected void internalSetBigContentTitle(CharSequence title) {
            mBigContentTitle = title;
        }

        protected void internalSetSummaryText(CharSequence cs) {
            mSummaryText = cs;
        }

        public Bundle getExtras() {
            return mExtras;
        }

        public void addExtras(Bundle extras) {
            if (extras != null) {
                mExtras.putAll(extras);
            }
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

        public CharSequence getBigText() {
            return mBigText;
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

    public static class BigPictureStyle extends Style {
        private Bitmap mPicture;
        private Bitmap mLargeIcon;
        private CharSequence mContentDescription;

        public BigPictureStyle() {}

        public BigPictureStyle(Builder builder) {}

        public BigPictureStyle bigPicture(Bitmap b) {
            mPicture = b;
            return this;
        }

        public BigPictureStyle bigLargeIcon(Bitmap b) {
            mLargeIcon = b;
            return this;
        }

        public BigPictureStyle setBigContentTitle(CharSequence title) {
            internalSetBigContentTitle(title);
            return this;
        }

        public BigPictureStyle setSummaryText(CharSequence cs) {
            internalSetSummaryText(cs);
            return this;
        }

        public BigPictureStyle setContentDescription(CharSequence contentDescription) {
            mContentDescription = contentDescription;
            return this;
        }
    }

    public static class InboxStyle extends Style {
        private final java.util.ArrayList<CharSequence> mTexts = new java.util.ArrayList<CharSequence>();

        public InboxStyle() {}

        public InboxStyle(Builder builder) {}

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

    public static class Builder {
        private final Context context;
        private String channelId;
        private CharSequence contentTitle;
        private CharSequence contentText;
        private CharSequence contentInfo;
        private CharSequence subText;
        private CharSequence tickerText;
        private CharSequence settingsText;
        private CharSequence[] remoteInputHistory;
        private int smallIcon;
        private int smallIconLevel;
        private Icon smallIconObj;
        private Bitmap largeIcon;
        private int color;
        private boolean colorized;
        private int defaults;
        private int priority = PRIORITY_DEFAULT;
        private int visibility = VISIBILITY_PRIVATE;
        private int number;
        private int progressMax;
        private int progress;
        private boolean progressIndeterminate;
        private int groupAlertBehavior;
        private int badgeIconType;
        private int foregroundServiceBehavior;
        private String category;
        private String group;
        private String sortKey;
        private String shortcutId;
        private long when;
        private boolean hasWhen;
        private boolean showWhen = true;
        private boolean usesChronometer;
        private boolean chronometerCountDown;
        private boolean autoCancel;
        private boolean ongoing;
        private boolean onlyAlertOnce;
        private boolean groupSummary;
        private boolean localOnly;
        private boolean colorizedSet;
        private boolean silent;
        private long timeoutAfter;
        private Uri sound;
        private AudioAttributes soundAttributes;
        private long[] vibrate;
        private int ledARGB;
        private int ledOnMS;
        private int ledOffMS;
        private PendingIntent contentIntent;
        private PendingIntent deleteIntent;
        private PendingIntent fullScreenIntent;
        private boolean fullScreenIntentHighPriority;
        private RemoteViews contentView;
        private RemoteViews bigContentView;
        private RemoteViews headsUpContentView;
        private Bundle extras = new Bundle();
        private final java.util.ArrayList<Action> actions = new java.util.ArrayList<Action>();
        private final java.util.ArrayList<Person> people = new java.util.ArrayList<Person>();
        private Style style;
        private Notification publicVersion;
        private PendingIntent deleteIntentRef;
        private int smallIconResId;
        private android.graphics.drawable.Icon largeIconObj;

        public Builder(Context context) {
            this.context = context;
        }

        public Builder(Context context, String channelId) {
            this.context = context;
            this.channelId = channelId;
        }

        public Builder setChannelId(String channelId) {
            this.channelId = channelId;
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
            contentInfo = info;
            return this;
        }

        public Builder setSubText(CharSequence text) {
            subText = text;
            return this;
        }

        public Builder setTicker(CharSequence tickerText) {
            this.tickerText = tickerText;
            return this;
        }

        public Builder setTicker(CharSequence tickerText, RemoteViews views) {
            this.tickerText = tickerText;
            return this;
        }

        public Builder setSettingsText(CharSequence text) {
            settingsText = text;
            return this;
        }

        public Builder setRemoteInputHistory(CharSequence[] text) {
            remoteInputHistory = text;
            return this;
        }

        public Builder setSmallIcon(int icon) {
            smallIcon = icon;
            smallIconResId = icon;
            return this;
        }

        public Builder setSmallIcon(int icon, int level) {
            smallIcon = icon;
            smallIconLevel = level;
            smallIconResId = icon;
            return this;
        }

        public Builder setSmallIcon(Icon icon) {
            smallIconObj = icon;
            return this;
        }

        public Builder setLargeIcon(Bitmap icon) {
            largeIcon = icon;
            return this;
        }

        public Builder setLargeIcon(Icon icon) {
            largeIconObj = icon;
            return this;
        }

        public Builder setColor(int argb) {
            color = argb;
            return this;
        }

        public Builder setColorized(boolean colorize) {
            colorized = colorize;
            colorizedSet = true;
            return this;
        }

        public Builder setDefaults(int defaults) {
            this.defaults = defaults;
            return this;
        }

        public Builder setPriority(int pri) {
            priority = pri;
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

        public Builder setGroupAlertBehavior(int groupAlertBehavior) {
            this.groupAlertBehavior = groupAlertBehavior;
            return this;
        }

        public Builder setBadgeIconType(int icon) {
            badgeIconType = icon;
            return this;
        }

        public Builder setForegroundServiceBehavior(int behavior) {
            foregroundServiceBehavior = behavior;
            return this;
        }

        public Builder setCategory(String category) {
            this.category = category;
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

        public Builder setSortKey(String sortKey) {
            this.sortKey = sortKey;
            return this;
        }

        public Builder setShortcutId(String shortcutId) {
            this.shortcutId = shortcutId;
            return this;
        }

        public Builder setWhen(long when) {
            this.when = when;
            hasWhen = true;
            return this;
        }

        public Builder setShowWhen(boolean show) {
            showWhen = show;
            return this;
        }

        public Builder setUsesChronometer(boolean b) {
            usesChronometer = b;
            return this;
        }

        public Builder setChronometerCountDown(boolean countDown) {
            chronometerCountDown = countDown;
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

        public Builder setLocalOnly(boolean b) {
            localOnly = b;
            return this;
        }

        public Builder setSilent(boolean silent) {
            this.silent = silent;
            return this;
        }

        public Builder setTimeoutAfter(long durationMs) {
            timeoutAfter = durationMs;
            return this;
        }

        public Builder setSound(Uri sound) {
            this.sound = sound;
            return this;
        }

        public Builder setSound(Uri sound, AudioAttributes audioAttributes) {
            this.sound = sound;
            soundAttributes = audioAttributes;
            return this;
        }

        public Builder setVibrate(long[] pattern) {
            vibrate = pattern;
            return this;
        }

        public Builder setLights(int argb, int onMs, int offMs) {
            ledARGB = argb;
            ledOnMS = onMs;
            ledOffMS = offMs;
            return this;
        }

        public Builder setContentIntent(PendingIntent intent) {
            contentIntent = intent;
            return this;
        }

        public Builder setDeleteIntent(PendingIntent intent) {
            deleteIntent = intent;
            deleteIntentRef = intent;
            return this;
        }

        public Builder setFullScreenIntent(PendingIntent intent, boolean highPriority) {
            fullScreenIntent = intent;
            fullScreenIntentHighPriority = highPriority;
            return this;
        }

        public Builder setContent(RemoteViews views) {
            contentView = views;
            return this;
        }

        public Builder setCustomContentView(RemoteViews views) {
            contentView = views;
            return this;
        }

        public Builder setCustomBigContentView(RemoteViews views) {
            bigContentView = views;
            return this;
        }

        public Builder setCustomHeadsUpContentView(RemoteViews views) {
            headsUpContentView = views;
            return this;
        }

        public Builder setStyle(Style style) {
            this.style = style;
            if (style != null) {
                style.setBuilder(this);
            }
            return this;
        }

        public Style getStyle() {
            return style;
        }

        public Builder addAction(Action action) {
            if (action != null) {
                actions.add(action);
            }
            return this;
        }

        public Builder addAction(int icon, CharSequence title, PendingIntent intent) {
            actions.add(new Action(icon, title, intent));
            return this;
        }

        public Builder addPerson(Person person) {
            if (person != null) {
                people.add(person);
            }
            return this;
        }

        public Builder addPerson(String uri) {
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

        public Builder setExtras(Bundle extras) {
            this.extras = extras != null ? extras : new Bundle();
            return this;
        }

        public Builder setPublicVersion(Notification n) {
            publicVersion = n;
            return this;
        }

        public Builder setAllowSystemGeneratedContextualActions(boolean allowed) {
            return this;
        }

        public Builder setBubbleMetadata(Notification.BubbleMetadata bubble) {
            return this;
        }

        public Builder setLocusId(android.content.LocusId locusId) {
            return this;
        }

        public Notification build() {
            Notification n = new Notification();
            n.channelId = channelId;
            n.contentTitle = contentTitle;
            n.contentText = contentText;
            n.contentInfo = contentInfo;
            n.subText = subText;
            n.tickerText = tickerText;
            n.icon = smallIcon != 0 ? smallIcon : smallIconResId;
            n.iconLevel = smallIconLevel;
            n.when = hasWhen ? when : System.currentTimeMillis();
            if (!showWhen) {
                n.when = 0L;
            }
            n.color = color;
            n.colorized = colorized;
            n.defaults = defaults;
            n.priority = priority;
            n.visibility = visibility;
            n.number = number;
            n.progressMax = progressMax;
            n.progress = progress;
            n.progressIndeterminate = progressIndeterminate;
            n.category = category;
            n.group = group;
            n.groupSummary = groupSummary;
            n.sortKey = sortKey;
            n.shortcutId = shortcutId;
            n.usesChronometer = usesChronometer;
            n.chronometerCountDown = chronometerCountDown;
            n.autoCancel = autoCancel;
            n.ongoing = ongoing;
            n.onlyAlertOnce = onlyAlertOnce;
            n.localOnly = localOnly;
            n.timeoutAfter = timeoutAfter;
            n.sound = sound;
            n.soundAttributes = soundAttributes;
            n.vibrate = vibrate;
            n.ledARGB = ledARGB;
            n.ledOnMS = ledOnMS;
            n.ledOffMS = ledOffMS;
            n.contentView = contentView;
            n.bigContentView = bigContentView;
            n.headsUpContentView = headsUpContentView;
            n.extras = extras;
            n.style = style;
            n.foregroundServiceBehavior = foregroundServiceBehavior;
            n.actions = new Action[actions.size()];
            for (int i = 0; i < actions.size(); i++) {
                n.actions[i] = actions.get(i);
            }
            n.people = new Person[people.size()];
            for (int i = 0; i < people.size(); i++) {
                n.people[i] = people.get(i);
            }
            n.showWhen = showWhen;
            if (autoCancel) {
                n.flags |= FLAG_AUTO_CANCEL;
            }
            if (ongoing) {
                n.flags |= FLAG_ONGOING_EVENT;
            }
            if (onlyAlertOnce) {
                n.flags |= FLAG_ONLY_ALERT_ONCE;
            }
            if (groupSummary) {
                n.flags |= FLAG_GROUP_SUMMARY;
            }
            if (localOnly) {
                n.flags |= FLAG_LOCAL_ONLY;
            }
            if (sound != null || vibrate != null || (defaults & (DEFAULT_SOUND | DEFAULT_VIBRATE)) != 0) {
                n.flags |= FLAG_SHOW_LIGHTS;
            }
            return n;
        }

        public Notification buildNotification() {
            return build();
        }
    }

    public static class BubbleMetadata {
        private PendingIntent intent;
        private Icon icon;
        private int desiredHeight;

        public BubbleMetadata() {}

        public PendingIntent getIntent() {
            return intent;
        }

        public Icon getIcon() {
            return icon;
        }

        public int getDesiredHeight() {
            return desiredHeight;
        }

        public static final class Builder {
            private final BubbleMetadata metadata = new BubbleMetadata();

            public Builder(PendingIntent intent, Icon icon) {
                metadata.intent = intent;
                metadata.icon = icon;
            }

            public Builder setDesiredHeight(int height) {
                metadata.desiredHeight = height;
                return this;
            }

            public Builder setAutoExpandBubble(boolean shouldExpand) {
                return this;
            }

            public Builder setSuppressNotification(boolean shouldSuppress) {
                return this;
            }

            public BubbleMetadata build() {
                return metadata;
            }
        }
    }
}
