package android.media;

public class AudioAttributes {
    public static final int USAGE_UNKNOWN = 0;
    public static final int USAGE_MEDIA = 1;
    public static final int USAGE_VOICE_COMMUNICATION = 2;
    public static final int USAGE_VOICE_COMMUNICATION_SIGNALLING = 3;
    public static final int USAGE_ALARM = 4;
    public static final int USAGE_NOTIFICATION = 5;
    public static final int USAGE_NOTIFICATION_RINGTONE = 6;
    public static final int USAGE_NOTIFICATION_COMMUNICATION_REQUEST = 7;
    public static final int USAGE_NOTIFICATION_COMMUNICATION_INSTANT = 8;
    public static final int USAGE_NOTIFICATION_COMMUNICATION_DELAYED = 9;
    public static final int USAGE_NOTIFICATION_EVENT = 10;
    public static final int USAGE_ASSISTANCE_ACCESSIBILITY = 11;
    public static final int USAGE_ASSISTANCE_NAVIGATION_GUIDANCE = 12;
    public static final int USAGE_ASSISTANCE_SONIFICATION = 13;
    public static final int USAGE_GAME = 14;
    public static final int USAGE_ASSISTANT = 16;

    public static final int CONTENT_TYPE_UNKNOWN = 0;
    public static final int CONTENT_TYPE_SPEECH = 1;
    public static final int CONTENT_TYPE_MUSIC = 2;
    public static final int CONTENT_TYPE_MOVIE = 3;
    public static final int CONTENT_TYPE_SONIFICATION = 4;

    public static final int FLAG_ALL = 0x3ff;
    public static final int FLAG_AUDIBILITY_ENFORCED = 0x1;
    public static final int FLAG_HW_AV_SYNC = 0x10;
    public static final int FLAG_LOW_LATENCY = 0x100;
    public static final int FLAG_DEEP_BUFFER = 0x200;

    private int usage = USAGE_UNKNOWN;
    private int contentType = CONTENT_TYPE_UNKNOWN;
    private int flags;
    private int capturePreset;

    private AudioAttributes() {}

    public int getUsage() {
        return usage;
    }

    public int getContentType() {
        return contentType;
    }

    public int getFlags() {
        return flags;
    }

    public int getCapturePreset() {
        return capturePreset;
    }

    public boolean equals(Object o) {
        if (this == o) {
            return true;
        }
        if (!(o instanceof AudioAttributes)) {
            return false;
        }
        AudioAttributes other = (AudioAttributes) o;
        return usage == other.usage && contentType == other.contentType && flags == other.flags;
    }

    public int hashCode() {
        return (usage * 31 + contentType) * 31 + flags;
    }

    public static class Builder {
        private final AudioAttributes attributes = new AudioAttributes();

        public Builder() {}

        public Builder(AudioAttributes source) {
            if (source != null) {
                attributes.usage = source.usage;
                attributes.contentType = source.contentType;
                attributes.flags = source.flags;
            }
        }

        public Builder setUsage(int usage) {
            attributes.usage = usage;
            return this;
        }

        public Builder setContentType(int contentType) {
            attributes.contentType = contentType;
            return this;
        }

        public Builder setFlags(int flags) {
            attributes.flags = flags;
            return this;
        }

        public Builder setAllowedCapturePolicy(int capturePolicy) {
            return this;
        }

        public Builder setSpatializationBehavior(int spatializationBehavior) {
            return this;
        }

        public Builder setHapticChannelsMuted(boolean muted) {
            return this;
        }

        public Builder setIsContentSpatialized(boolean spatialized) {
            return this;
        }

        public AudioAttributes build() {
            return attributes;
        }
    }
}
