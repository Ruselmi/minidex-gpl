package android.media;

public class AudioTrack {
    public AudioTrack(int p0, int p1, int p2, int p3, int p4, int p5) {}
    public AudioTrack(int p0, int p1, int p2, int p3, int p4, int p5, int p6) {}
    public AudioTrack(android.media.AudioAttributes p0, android.media.AudioFormat p1, int p2, int p3, int p4) {}
    public void flush() {}
    public int getAudioSessionId() { return 0; }
    public static int getMinBufferSize(int p0, int p1, int p2) { return 0; }
    public int getPlayState() { return 0; }
    public int getPlaybackHeadPosition() { return 0; }
    public int getSampleRate() { return 0; }
    public int getState() { return 0; }
    public boolean getTimestamp(android.media.AudioTimestamp p0) { return false; }
    public static boolean isDirectPlaybackSupported(android.media.AudioFormat p0, android.media.AudioAttributes p1) { return false; }
    public boolean isOffloadedPlayback() { return false; }
    public void pause() {}
    public void play() {}
    public void registerStreamEventCallback(java.util.concurrent.Executor p0, android.media.AudioTrack.StreamEventCallback p1) {}
    public void release() {}
    public void setLogSessionId(android.media.metrics.LogSessionId p0) {}
    public void setOffloadDelayPadding(int p0, int p1) {}
    public void setOffloadEndOfStream() {}
    public boolean setPreferredDevice(android.media.AudioDeviceInfo p0) { return false; }
    public int setStereoVolume(float p0, float p1) { return 0; }
    public int setVolume(float p0) { return 0; }
    public void stop() {}
    public void unregisterStreamEventCallback(android.media.AudioTrack.StreamEventCallback p0) {}
    public int write(java.nio.ByteBuffer p0, int p1, int p2) { return 0; }
    public int write(byte[] p0, int p1, int p2) { return 0; }
    public static class Builder {
        public Builder() {}
        public android.media.AudioTrack build() { return null; }
        public android.media.AudioTrack.Builder setAudioAttributes(android.media.AudioAttributes p0) { return null; }
        public android.media.AudioTrack.Builder setAudioFormat(android.media.AudioFormat p0) { return null; }
        public android.media.AudioTrack.Builder setBufferSizeInBytes(int p0) { return null; }
        public android.media.AudioTrack.Builder setOffloadedPlayback(boolean p0) { return null; }
        public android.media.AudioTrack.Builder setSessionId(int p0) { return null; }
        public android.media.AudioTrack.Builder setTransferMode(int p0) { return null; }
    }
    public static class StreamEventCallback {
        public StreamEventCallback() {}
    }
}
