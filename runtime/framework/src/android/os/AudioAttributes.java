package android.os;

public final class AudioAttributes {
    public static final int USAGE_UNKNOWN = 0;
    public static final int CONTENT_TYPE_UNKNOWN = 0;

    private AudioAttributes() {}

    public static class Builder {
        public Builder() {}

        public Builder setUsage(int usage) {
            return this;
        }

        public Builder setContentType(int contentType) {
            return this;
        }

        public AudioAttributes build() {
            return new AudioAttributes();
        }
    }
}
