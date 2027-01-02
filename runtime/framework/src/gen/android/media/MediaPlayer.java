package android.media;

import android.content.Context;
import android.net.Uri;
import android.view.Surface;

import java.io.IOException;

public class MediaPlayer {
    public static final int MEDIA_ERROR_UNKNOWN = 1;
    public static final int MEDIA_ERROR_SERVER_DIED = 100;
    public static final int MEDIA_ERROR_NOT_VALID_FOR_PROGRESSIVE_PLAYBACK = 200;
    public static final int MEDIA_ERROR_IO = -1004;
    public static final int MEDIA_ERROR_MALFORMED = -1007;
    public static final int MEDIA_ERROR_UNSUPPORTED = -1010;
    public static final int MEDIA_ERROR_TIMED_OUT = -110;

    public static final int MEDIA_INFO_UNKNOWN = 1;
    public static final int MEDIA_INFO_STARTED_AS_NEXT = 2;
    public static final int MEDIA_INFO_VIDEO_RENDERING_START = 3;
    public static final int MEDIA_INFO_VIDEO_TRACK_LAGGING = 700;
    public static final int MEDIA_INFO_BUFFERING_START = 701;
    public static final int MEDIA_INFO_BUFFERING_END = 702;
    public static final int MEDIA_INFO_METADATA_UPDATE = 802;

    public static final int SEEK_CLOSEST = 3;
    public static final int SEEK_CLOSEST_SYNC = 2;
    public static final int SEEK_NEXT_SYNC = 1;
    public static final int SEEK_PREVIOUS_SYNC = 0;

    private boolean playing;
    private boolean looping;
    private boolean released;
    private boolean prepared;
    private int currentPosition;
    private int duration;
    private int videoWidth;
    private int videoHeight;
    private float leftVolume = 1.0f;
    private float rightVolume = 1.0f;
    private String dataSource;
    private Surface surface;
    private AudioAttributes audioAttributes;
    private TrackInfo[] trackInfo = new TrackInfo[0];
    private OnPreparedListener onPreparedListener;
    private OnCompletionListener onCompletionListener;
    private OnErrorListener onErrorListener;
    private OnInfoListener onInfoListener;
    private OnBufferingUpdateListener onBufferingUpdateListener;
    private OnVideoSizeChangedListener onVideoSizeChangedListener;
    private OnSeekCompleteListener onSeekCompleteListener;

    public MediaPlayer() {}

    public static MediaPlayer create(Context context, int resid) {
        MediaPlayer player = new MediaPlayer();
        player.prepared = true;
        return player;
    }

    public static MediaPlayer create(Context context, int resid, AudioAttributes audioAttributes, int audioSessionId) {
        MediaPlayer player = new MediaPlayer();
        player.audioAttributes = audioAttributes;
        player.prepared = true;
        return player;
    }

    public static MediaPlayer create(Context context, Uri uri) {
        MediaPlayer player = new MediaPlayer();
        player.dataSource = uri != null ? uri.toString() : null;
        player.prepared = true;
        return player;
    }

    public void setDataSource(Context context, Uri uri) throws IOException, IllegalArgumentException, SecurityException, IllegalStateException {
        dataSource = uri != null ? uri.toString() : null;
    }

    public void setDataSource(Context context, Uri uri, java.util.Map<String, String> headers)
            throws IOException, IllegalArgumentException, SecurityException, IllegalStateException {
        setDataSource(context, uri);
    }

    public void setDataSource(String path) throws IOException, IllegalArgumentException, SecurityException, IllegalStateException {
        dataSource = path;
    }

    public void setDataSource(java.io.FileDescriptor fd) throws IOException, IllegalArgumentException, IllegalStateException {
        dataSource = null;
    }

    public void setDataSource(java.io.FileDescriptor fd, long offset, long length)
            throws IOException, IllegalArgumentException, IllegalStateException {
        dataSource = null;
    }

    public String getDataSource() {
        return dataSource;
    }

    public void prepare() throws IOException, IllegalStateException {
        prepared = true;
    }

    public void prepareAsync() throws IllegalStateException {
        prepared = true;
    }

    public void start() throws IllegalStateException {
        playing = true;
    }

    public void pause() throws IllegalStateException {
        playing = false;
    }

    public void stop() throws IllegalStateException {
        playing = false;
        currentPosition = 0;
    }

    public void release() {
        playing = false;
        released = true;
        prepared = false;
    }

    public void reset() {
        playing = false;
        prepared = false;
        currentPosition = 0;
        duration = 0;
        dataSource = null;
        surface = null;
    }

    public boolean isPlaying() {
        return playing;
    }

    public boolean isLooping() {
        return looping;
    }

    public void setLooping(boolean looping) {
        this.looping = looping;
    }

    public int getCurrentPosition() {
        return currentPosition;
    }

    public int getDuration() {
        return duration;
    }

    public void seekTo(int msec) throws IllegalStateException {
        if (msec < 0) {
            msec = 0;
        }
        if (duration > 0 && msec > duration) {
            msec = duration;
        }
        currentPosition = msec;
    }

    public void seekTo(long msec, int mode) throws IllegalStateException {
        seekTo((int) msec);
    }

    public int getVideoWidth() {
        return videoWidth;
    }

    public int getVideoHeight() {
        return videoHeight;
    }

    public void setVideoSize(int videoWidth, int videoHeight) {
        this.videoWidth = videoWidth;
        this.videoHeight = videoHeight;
    }

    public void setSurface(Surface surface) {
        this.surface = surface;
    }

    public void setScreenOnWhilePlaying(boolean screenOn) {}

    public void setVolume(float leftVolume, float rightVolume) {
        this.leftVolume = leftVolume;
        this.rightVolume = rightVolume;
    }

    public float getLeftVolume() {
        return leftVolume;
    }

    public float getRightVolume() {
        return rightVolume;
    }

    public void setAudioStreamType(int streamtype) {}

    public void setAudioAttributes(AudioAttributes attributes) {
        this.audioAttributes = attributes;
    }

    public AudioAttributes getAudioAttributes() {
        return audioAttributes;
    }

    public int getAudioSessionId() {
        return 0;
    }

    public android.os.PersistableBundle getMetrics() {
        return null;
    }

    public TrackInfo[] getTrackInfo() {
        return trackInfo;
    }

    public void setOnPreparedListener(OnPreparedListener listener) {
        onPreparedListener = listener;
    }

    public void setOnCompletionListener(OnCompletionListener listener) {
        onCompletionListener = listener;
    }

    public void setOnErrorListener(OnErrorListener listener) {
        onErrorListener = listener;
    }

    public void setOnInfoListener(OnInfoListener listener) {
        onInfoListener = listener;
    }

    public void setOnBufferingUpdateListener(OnBufferingUpdateListener listener) {
        onBufferingUpdateListener = listener;
    }

    public void setOnVideoSizeChangedListener(OnVideoSizeChangedListener listener) {
        onVideoSizeChangedListener = listener;
    }

    public void setOnSeekCompleteListener(OnSeekCompleteListener listener) {
        onSeekCompleteListener = listener;
    }

    public OnPreparedListener getOnPreparedListener() {
        return onPreparedListener;
    }

    public OnCompletionListener getOnCompletionListener() {
        return onCompletionListener;
    }

    public OnErrorListener getOnErrorListener() {
        return onErrorListener;
    }

    public boolean isReleased() {
        return released;
    }

    public boolean isPrepared() {
        return prepared;
    }

    public interface OnPreparedListener {
        void onPrepared(MediaPlayer mp);
    }

    public interface OnCompletionListener {
        void onCompletion(MediaPlayer mp);
    }

    public interface OnErrorListener {
        boolean onError(MediaPlayer mp, int what, int extra);
    }

    public interface OnInfoListener {
        boolean onInfo(MediaPlayer mp, int what, int extra);
    }

    public interface OnBufferingUpdateListener {
        void onBufferingUpdate(MediaPlayer mp, int percent);
    }

    public interface OnVideoSizeChangedListener {
        void onVideoSizeChanged(MediaPlayer mp, int width, int height);
    }

    public interface OnSeekCompleteListener {
        void onSeekComplete(MediaPlayer mp);
    }

    public static class TrackInfo {
        private final MediaFormat format;
        private final int trackType;
        private final String language;

        public TrackInfo() {
            this(null, 0, null);
        }

        public TrackInfo(MediaFormat format, int trackType, String language) {
            this.format = format;
            this.trackType = trackType;
            this.language = language;
        }

        public MediaFormat getFormat() {
            return format;
        }

        public int getTrackType() {
            return trackType;
        }

        public String getLanguage() {
            return language;
        }

        public boolean isFormatThumbnail() {
            return false;
        }
    }
}
