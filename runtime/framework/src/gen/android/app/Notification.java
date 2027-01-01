package android.app;

public class Notification {
    public Notification() {}
    public java.lang.String getGroup() { return null; }
    public static class Action {
        public static class Builder {
            public Builder(int p0, java.lang.CharSequence p1, android.app.PendingIntent p2) {}
            public Builder(android.graphics.drawable.Icon p0, java.lang.CharSequence p1, android.app.PendingIntent p2) {}
            public android.app.Notification.Action.Builder addExtras(android.os.Bundle p0) { return null; }
            public android.app.Notification.Action.Builder addRemoteInput(android.app.RemoteInput p0) { return null; }
            public android.app.Notification.Action build() { return null; }
            public android.app.Notification.Action.Builder setAllowGeneratedReplies(boolean p0) { return null; }
            public android.app.Notification.Action.Builder setAuthenticationRequired(boolean p0) { return null; }
            public android.app.Notification.Action.Builder setContextual(boolean p0) { return null; }
            public android.app.Notification.Action.Builder setSemanticAction(int p0) { return null; }
        }
    }
    public static class BigTextStyle {
        public BigTextStyle(android.app.Notification.Builder p0) {}
        public android.app.Notification.BigTextStyle bigText(java.lang.CharSequence p0) { return null; }
        public android.app.Notification.BigTextStyle setBigContentTitle(java.lang.CharSequence p0) { return null; }
        public android.app.Notification.BigTextStyle setSummaryText(java.lang.CharSequence p0) { return null; }
    }
    public static class Builder {
        public Builder(android.content.Context p0) {}
        public Builder(android.content.Context p0, java.lang.String p1) {}
        public android.app.Notification.Builder addAction(android.app.Notification.Action p0) { return null; }
        public android.app.Notification.Builder addPerson(android.app.Person p0) { return null; }
        public android.app.Notification.Builder addPerson(java.lang.String p0) { return null; }
        public android.app.Notification build() { return null; }
        public android.app.Notification.Builder setAllowSystemGeneratedContextualActions(boolean p0) { return null; }
        public android.app.Notification.Builder setAutoCancel(boolean p0) { return null; }
        public android.app.Notification.Builder setBadgeIconType(int p0) { return null; }
        public android.app.Notification.Builder setBubbleMetadata(android.app.Notification.BubbleMetadata p0) { return null; }
        public android.app.Notification.Builder setCategory(java.lang.String p0) { return null; }
        public android.app.Notification.Builder setColor(int p0) { return null; }
        public android.app.Notification.Builder setColorized(boolean p0) { return null; }
        public android.app.Notification.Builder setContent(android.widget.RemoteViews p0) { return null; }
        public android.app.Notification.Builder setContentInfo(java.lang.CharSequence p0) { return null; }
        public android.app.Notification.Builder setContentIntent(android.app.PendingIntent p0) { return null; }
        public android.app.Notification.Builder setContentText(java.lang.CharSequence p0) { return null; }
        public android.app.Notification.Builder setContentTitle(java.lang.CharSequence p0) { return null; }
        public android.app.Notification.Builder setCustomBigContentView(android.widget.RemoteViews p0) { return null; }
        public android.app.Notification.Builder setCustomContentView(android.widget.RemoteViews p0) { return null; }
        public android.app.Notification.Builder setCustomHeadsUpContentView(android.widget.RemoteViews p0) { return null; }
        public android.app.Notification.Builder setDefaults(int p0) { return null; }
        public android.app.Notification.Builder setDeleteIntent(android.app.PendingIntent p0) { return null; }
        public android.app.Notification.Builder setExtras(android.os.Bundle p0) { return null; }
        public android.app.Notification.Builder setForegroundServiceBehavior(int p0) { return null; }
        public android.app.Notification.Builder setFullScreenIntent(android.app.PendingIntent p0, boolean p1) { return null; }
        public android.app.Notification.Builder setGroup(java.lang.String p0) { return null; }
        public android.app.Notification.Builder setGroupAlertBehavior(int p0) { return null; }
        public android.app.Notification.Builder setGroupSummary(boolean p0) { return null; }
        public android.app.Notification.Builder setLargeIcon(android.graphics.Bitmap p0) { return null; }
        public android.app.Notification.Builder setLights(int p0, int p1, int p2) { return null; }
        public android.app.Notification.Builder setLocalOnly(boolean p0) { return null; }
        public android.app.Notification.Builder setLocusId(android.content.LocusId p0) { return null; }
        public android.app.Notification.Builder setNumber(int p0) { return null; }
        public android.app.Notification.Builder setOngoing(boolean p0) { return null; }
        public android.app.Notification.Builder setOnlyAlertOnce(boolean p0) { return null; }
        public android.app.Notification.Builder setPriority(int p0) { return null; }
        public android.app.Notification.Builder setProgress(int p0, int p1, boolean p2) { return null; }
        public android.app.Notification.Builder setPublicVersion(android.app.Notification p0) { return null; }
        public android.app.Notification.Builder setRemoteInputHistory(java.lang.CharSequence[] p0) { return null; }
        public android.app.Notification.Builder setSettingsText(java.lang.CharSequence p0) { return null; }
        public android.app.Notification.Builder setShortcutId(java.lang.String p0) { return null; }
        public android.app.Notification.Builder setShowWhen(boolean p0) { return null; }
        public android.app.Notification.Builder setSmallIcon(int p0, int p1) { return null; }
        public android.app.Notification.Builder setSmallIcon(android.graphics.drawable.Icon p0) { return null; }
        public android.app.Notification.Builder setSortKey(java.lang.String p0) { return null; }
        public android.app.Notification.Builder setSound(android.net.Uri p0) { return null; }
        public android.app.Notification.Builder setSound(android.net.Uri p0, android.media.AudioAttributes p1) { return null; }
        public android.app.Notification.Builder setSubText(java.lang.CharSequence p0) { return null; }
        public android.app.Notification.Builder setTicker(java.lang.CharSequence p0, android.widget.RemoteViews p1) { return null; }
        public android.app.Notification.Builder setTimeoutAfter(long p0) { return null; }
        public android.app.Notification.Builder setUsesChronometer(boolean p0) { return null; }
        public android.app.Notification.Builder setVibrate(long[] p0) { return null; }
        public android.app.Notification.Builder setVisibility(int p0) { return null; }
        public android.app.Notification.Builder setWhen(long p0) { return null; }
    }
    public static class BubbleMetadata {
    }
}
