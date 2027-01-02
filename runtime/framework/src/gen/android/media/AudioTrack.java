package android.media;

import java.nio.ByteBuffer;

public class AudioTrack {
    public static final int PLAYSTATE_STOPPED = 1;
    public static final int PLAYSTATE_PAUSED = 2;
    public static final int PLAYSTATE_PLAYING = 3;

    public static final int STATE_UNINITIALIZED = 0;
    public static final int STATE_INITIALIZED = 1;

    public static final int MODE_STATIC = 0;
    public static final int MODE_STREAM = 1;

    public static final int WRITE_BLOCKING = 0;
    public static final int WRITE_NON_BLOCKING = 1;

    public static final int SUCCESS = 0;
    public static final int ERROR = -1;
    public static final int ERROR_BAD_VALUE = -2;
    public static final int ERROR_INVALID_OPERATION = -3;
    public static final int ERROR_DEAD_OBJECT = -6;

    public static final int ROUTE_TYPE_LOW_LATENCY = 4;

    private int state = STATE_INITIALIZED;
    private int playState = PLAYSTATE_STOPPED;
    private int sampleRate = 44100;
    private int channelCount = 2;
    private int channelMask;
    private int encoding = AudioFormat.ENCODING_PCM_16BIT;
    private int audioSessionId;
    private int bufferSizeInBytes;
    private int transferMode = MODE_STREAM;
    private boolean offloaded;
    private float volume = 1.0f;
    private long framesWritten;
    private long playbackHeadPosition;
    private AudioAttributes audioAttributes;

    public AudioTrack(int streamType, int sampleRateInHz, int channelConfig, int audioFormat, int bufferSizeInBytes, int mode) {
        init(sampleRateInHz, channelConfig, audioFormat, bufferSizeInBytes, mode);
    }

    public AudioTrack(int streamType, int sampleRateInHz, int channelConfig, int audioFormat, int bufferSizeInBytes, int mode, int audioSessionId) {
        init(sampleRateInHz, channelConfig, audioFormat, bufferSizeInBytes, mode);
        this.audioSessionId = audioSessionId;
    }

    public AudioTrack(AudioAttributes attributes, AudioFormat format, int bufferSizeInBytes, int mode, int sessionId) {
        this.audioAttributes = attributes;
        if (format != null) {
            init(format.getSampleRate(), format.getChannelMask(), format.getEncoding(), bufferSizeInBytes, mode);
        } else {
            init(44100, 3, AudioFormat.ENCODING_PCM_16BIT, bufferSizeInBytes, mode);
        }
        this.audioSessionId = sessionId;
    }

    private AudioTrack(Builder builder) {
        audioAttributes = builder.audioAttributes;
        if (builder.format != null) {
            init(builder.format.getSampleRate(), builder.format.getChannelMask(), builder.format.getEncoding(), builder.bufferSizeInBytes, builder.transferMode);
        } else {
            init(44100, 3, AudioFormat.ENCODING_PCM_16BIT, builder.bufferSizeInBytes, builder.transferMode);
        }
        this.audioSessionId = builder.sessionId;
        this.offloaded = builder.offloaded;
    }

    private void init(int sampleRateInHz, int channelConfig, int audioFormat, int bufferSizeInBytes, int mode) {
        this.sampleRate = sampleRateInHz > 0 ? sampleRateInHz : 44100;
        this.channelMask = channelConfig;
        this.channelCount = channelCountFor(channelConfig);
        this.encoding = audioFormat;
        this.bufferSizeInBytes = bufferSizeInBytes > 0 ? bufferSizeInBytes : 4096;
        this.transferMode = mode;
        this.state = this.sampleRate > 0 ? STATE_INITIALIZED : STATE_UNINITIALIZED;
    }

    private static int channelCountFor(int channelMask) {
        if (channelMask == AudioFormat.CHANNEL_OUT_MONO || channelMask == AudioFormat.CHANNEL_IN_MONO) {
            return 1;
        }
        if (channelMask == AudioFormat.CHANNEL_OUT_STEREO || channelMask == AudioFormat.CHANNEL_IN_STEREO) {
            return 2;
        }
        int count = 0;
        int mask = channelMask;
        while (mask != 0) {
            count += mask & 1;
            mask >>>= 1;
        }
        return count > 0 ? count : 1;
    }

    private static int bytesPerSample(int encoding) {
        switch (encoding) {
            case AudioFormat.ENCODING_PCM_8BIT:
                return 1;
            case AudioFormat.ENCODING_PCM_FLOAT:
                return 4;
            default:
                return 2;
        }
    }

    public static int getMinBufferSize(int sampleRateInHz, int channelConfig, int audioFormat) {
        if (sampleRateInHz <= 0) {
            return ERROR_BAD_VALUE;
        }
        int channels = channelCountFor(channelConfig);
        int bytes = sampleRateInHz * channels * bytesPerSample(audioFormat) / 20;
        return bytes < 1024 ? 1024 : (bytes + 1023) & ~1023;
    }

    public int getState() {
        return state;
    }

    public int getPlayState() {
        return playState;
    }

    public int getSampleRate() {
        return sampleRate;
    }

    public int getChannelCount() {
        return channelCount;
    }

    public int getChannelConfiguration() {
        return channelMask;
    }

    public int getAudioFormat() {
        return encoding;
    }

    public int getBufferSizeInFrames() {
        return bufferSizeInBytes / (channelCount * bytesPerSample(encoding));
    }

    public int getBufferCapacityInFrames() {
        return getBufferSizeInFrames();
    }

    public int getAudioSessionId() {
        return audioSessionId;
    }

    public int getPlaybackHeadPosition() {
        return (int) playbackHeadPosition;
    }

    public int getUnderrunCount() {
        return 0;
    }

    public boolean isOffloadedPlayback() {
        return offloaded;
    }

    public AudioAttributes getAudioAttributes() {
        return audioAttributes;
    }

    public void play() throws IllegalStateException {
        if (state == STATE_INITIALIZED) {
            playState = PLAYSTATE_PLAYING;
        }
    }

    public void pause() throws IllegalStateException {
        if (playState == PLAYSTATE_PLAYING) {
            playState = PLAYSTATE_PAUSED;
        }
    }

    public void stop() throws IllegalStateException {
        playState = PLAYSTATE_STOPPED;
        playbackHeadPosition = 0;
    }

    public void flush() {
        playbackHeadPosition = 0;
        framesWritten = 0;
    }

    public void release() {
        playState = PLAYSTATE_STOPPED;
        state = STATE_UNINITIALIZED;
    }

    public int write(byte[] audioData, int offsetInBytes, int sizeInBytes) {
        if (state != STATE_INITIALIZED) {
            return ERROR_INVALID_OPERATION;
        }
        if (audioData == null || offsetInBytes < 0 || sizeInBytes < 0 || offsetInBytes + sizeInBytes > audioData.length) {
            return ERROR_BAD_VALUE;
        }
        int frameSize = channelCount * bytesPerSample(encoding);
        framesWritten += sizeInBytes / frameSize;
        if (playState == PLAYSTATE_PLAYING) {
            playbackHeadPosition = framesWritten;
        }
        return sizeInBytes;
    }

    public int write(ByteBuffer audioData, int sizeInBytes, int writeMode) {
        if (audioData == null) {
            return ERROR_BAD_VALUE;
        }
        int toWrite = Math.min(sizeInBytes, audioData.remaining());
        byte[] bytes = new byte[toWrite];
        audioData.get(bytes);
        return write(bytes, 0, toWrite);
    }

    public int setVolume(float gain) {
        volume = gain;
        return SUCCESS;
    }

    public int setStereoVolume(float leftGain, float rightGain) {
        volume = leftGain;
        return SUCCESS;
    }

    public float getVolume() {
        return volume;
    }

    public boolean setPreferredDevice(AudioDeviceInfo deviceInfo) {
        return false;
    }

    public AudioDeviceInfo getPreferredDevice() {
        return null;
    }

    public AudioDeviceInfo getRoutedDevice() {
        return null;
    }

    public boolean getTimestamp(AudioTimestamp timestamp) {
        if (timestamp == null) {
            return false;
        }
        timestamp.framePosition = playbackHeadPosition;
        timestamp.nanoTime = 0L;
        return playState == PLAYSTATE_PLAYING;
    }

    public static boolean isDirectPlaybackSupported(AudioFormat format, AudioAttributes attributes) {
        return false;
    }

    public void registerStreamEventCallback(java.util.concurrent.Executor executor, StreamEventCallback eventCallback) {}

    public void unregisterStreamEventCallback(StreamEventCallback eventCallback) {}

    public void setOffloadDelayPadding(int delayInFrames, int paddingInFrames) {}

    public void setOffloadEndOfStream() {}

    public void setLogSessionId(android.media.metrics.LogSessionId logSessionId) {}

    public static class Builder {
        private AudioAttributes audioAttributes;
        private AudioFormat format;
        private int bufferSizeInBytes;
        private int transferMode = MODE_STREAM;
        private int sessionId;
        private boolean offloaded;

        public Builder() {}

        public Builder setAudioAttributes(AudioAttributes attributes) {
            audioAttributes = attributes;
            return this;
        }

        public Builder setAudioFormat(AudioFormat format) {
            this.format = format;
            return this;
        }

        public Builder setBufferSizeInBytes(int bufferSizeInBytes) {
            this.bufferSizeInBytes = bufferSizeInBytes;
            return this;
        }

        public Builder setTransferMode(int mode) {
            transferMode = mode;
            return this;
        }

        public Builder setSessionId(int sessionId) {
            this.sessionId = sessionId;
            return this;
        }

        public Builder setOffloadedPlayback(boolean playback) {
            offloaded = playback;
            return this;
        }

        public AudioTrack build() {
            return new AudioTrack(this);
        }
    }

    public static class StreamEventCallback {
        public StreamEventCallback() {}

        public void onTearDown(AudioTrack track) {}

        public void onPresentationEnded(AudioTrack track) {}

        public void onDataRequest(AudioTrack track, int sizeInFrames) {}
    }
}
