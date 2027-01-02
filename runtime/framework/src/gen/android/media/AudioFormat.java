package android.media;

public class AudioFormat {
    public static final int ENCODING_UNKNOWN = 0;
    public static final int ENCODING_PCM_16BIT = 2;
    public static final int ENCODING_PCM_8BIT = 3;
    public static final int ENCODING_PCM_FLOAT = 4;
    public static final int ENCODING_AC3 = 5;
    public static final int ENCODING_MP3 = 9;
    public static final int ENCODING_AAC_LC = 10;
    public static final int ENCODING_OPUS = 20;

    public static final int CHANNEL_OUT_MONO = 4;
    public static final int CHANNEL_OUT_STEREO = 12;
    public static final int CHANNEL_OUT_FRONT_LEFT = 4;
    public static final int CHANNEL_OUT_FRONT_RIGHT = 8;
    public static final int CHANNEL_OUT_CENTER = 16;
    public static final int CHANNEL_OUT_LOW_FREQUENCY = 32;
    public static final int CHANNEL_OUT_5POINT1 = 252;
    public static final int CHANNEL_OUT_7POINT1_SURROUND = 6396;
    public static final int CHANNEL_IN_MONO = 16;
    public static final int CHANNEL_IN_STEREO = 12;

    private final int sampleRate;
    private final int channelMask;
    private final int encoding;

    private AudioFormat(int sampleRate, int channelMask, int encoding) {
        this.sampleRate = sampleRate;
        this.channelMask = channelMask;
        this.encoding = encoding;
    }

    public int getSampleRate() {
        return sampleRate;
    }

    public int getChannelMask() {
        return channelMask;
    }

    public int getChannelCount() {
        int count = 0;
        int mask = channelMask;
        while (mask != 0) {
            count += mask & 1;
            mask >>>= 1;
        }
        return count;
    }

    public int getEncoding() {
        return encoding;
    }

    public static class Builder {
        private int sampleRate = 44100;
        private int channelMask = CHANNEL_OUT_STEREO;
        private int encoding = ENCODING_PCM_16BIT;

        public Builder() {}

        public Builder(AudioFormat source) {
            if (source != null) {
                sampleRate = source.sampleRate;
                channelMask = source.channelMask;
                encoding = source.encoding;
            }
        }

        public Builder setSampleRate(int sampleRate) {
            this.sampleRate = sampleRate;
            return this;
        }

        public Builder setChannelMask(int channelMask) {
            this.channelMask = channelMask;
            return this;
        }

        public Builder setEncoding(int encoding) {
            this.encoding = encoding;
            return this;
        }

        public AudioFormat build() {
            return new AudioFormat(sampleRate, channelMask, encoding);
        }
    }
}
