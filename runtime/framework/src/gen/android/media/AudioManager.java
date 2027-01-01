package android.media;

public class AudioManager {
    public int abandonAudioFocus(android.media.AudioManager.OnAudioFocusChangeListener p0) { return 0; }
    public int generateAudioSessionId() { return 0; }
    public int getMode() { return 0; }
    public int getRingerMode() { return 0; }
    public android.media.Spatializer getSpatializer() { return null; }
    public int getStreamMaxVolume(int p0) { return 0; }
    public int getStreamMinVolume(int p0) { return 0; }
    public int getStreamVolume(int p0) { return 0; }
    public boolean isMusicActive() { return false; }
    public boolean isSpeakerphoneOn() { return false; }
    public boolean isStreamMute(int p0) { return false; }
    public void playSoundEffect(int p0) {}
    public int requestAudioFocus(android.media.AudioManager.OnAudioFocusChangeListener p0, int p1, int p2) { return 0; }
    public static class OnAudioFocusChangeListener {
    }
}
