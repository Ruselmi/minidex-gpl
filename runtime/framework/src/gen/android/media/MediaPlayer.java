package android.media;

public class MediaPlayer {
    public MediaPlayer() {}
    public static android.media.MediaPlayer create(android.content.Context p0, int p1) { return null; }
    public static android.media.MediaPlayer create(android.content.Context p0, int p1, android.media.AudioAttributes p2, int p3) { return null; }
    public int getCurrentPosition() { return 0; }
    public int getDuration() { return 0; }
    public android.os.PersistableBundle getMetrics() { return null; }
    public android.media.MediaPlayer.TrackInfo[] getTrackInfo() { return null; }
    public int getVideoHeight() { return 0; }
    public int getVideoWidth() { return 0; }
    public boolean isPlaying() { return false; }
    public void pause() {}
    public void prepareAsync() {}
    public void release() {}
    public void reset() {}
    public void seekTo(int p0) {}
    public void setAudioStreamType(int p0) {}
    public void setDataSource(android.content.Context p0, android.net.Uri p1) {}
    public void setLooping(boolean p0) {}
    public void setOnBufferingUpdateListener(android.media.MediaPlayer.OnBufferingUpdateListener p0) {}
    public void setOnCompletionListener(android.media.MediaPlayer.OnCompletionListener p0) {}
    public void setOnErrorListener(android.media.MediaPlayer.OnErrorListener p0) {}
    public void setOnInfoListener(android.media.MediaPlayer.OnInfoListener p0) {}
    public void setOnPreparedListener(android.media.MediaPlayer.OnPreparedListener p0) {}
    public void setOnVideoSizeChangedListener(android.media.MediaPlayer.OnVideoSizeChangedListener p0) {}
    public void setScreenOnWhilePlaying(boolean p0) {}
    public void setSurface(android.view.Surface p0) {}
    public void setVolume(float p0, float p1) {}
    public void start() {}
    public void stop() {}
    public static class OnBufferingUpdateListener {
    }
    public static class OnCompletionListener {
    }
    public static class OnErrorListener {
    }
    public static class OnInfoListener {
    }
    public static class OnPreparedListener {
    }
    public static class OnVideoSizeChangedListener {
    }
    public static class TrackInfo {
        public android.media.MediaFormat getFormat() { return null; }
        public int getTrackType() { return 0; }
    }
}
