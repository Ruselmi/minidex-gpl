package android.media;

import android.content.Context;
import android.content.res.AssetFileDescriptor;

import java.util.HashMap;

public class SoundPool {
    public interface OnLoadCompleteListener {
        void onLoadComplete(SoundPool soundPool, int sampleId, int status);
    }

    public interface OnErrorListener {
        void onError(SoundPool soundPool, int sampleId, int errorCode);
    }

    private final int maxStreams;
    private final HashMap<Integer, Integer> loaded = new HashMap<Integer, Integer>();
    private final HashMap<Integer, Integer> playing = new HashMap<Integer, Integer>();
    private final HashMap<Integer, Float> volumes = new HashMap<Integer, Float>();
    private final HashMap<Integer, Float> rates = new HashMap<Integer, Float>();
    private OnLoadCompleteListener loadListener;
    private OnErrorListener errorListener;
    private int nextSoundId = 1;
    private int nextStreamId = 1;
    private boolean released;
    private boolean autoPause;
    private boolean autoResume;

    public SoundPool(int maxStreams, int streamType, int srcQuality) {
        this.maxStreams = maxStreams;
    }

    private SoundPool(Builder builder) {
        this.maxStreams = builder.maxStreams;
    }

    public int load(Context context, int resId, int priority) {
        int id = nextSoundId++;
        loaded.put(Integer.valueOf(id), Integer.valueOf(resId));
        if (loadListener != null) {
            loadListener.onLoadComplete(this, id, 0);
        }
        return id;
    }

    public int load(String path, int priority) {
        int id = nextSoundId++;
        loaded.put(Integer.valueOf(id), Integer.valueOf(0));
        if (loadListener != null) {
            loadListener.onLoadComplete(this, id, 0);
        }
        return id;
    }

    public int load(AssetFileDescriptor afd, int priority) {
        int id = nextSoundId++;
        loaded.put(Integer.valueOf(id), Integer.valueOf(0));
        if (loadListener != null) {
            loadListener.onLoadComplete(this, id, 0);
        }
        return id;
    }

    public int play(int soundID, float leftVolume, float rightVolume, int priority, int loop, float rate) {
        if (released || !loaded.containsKey(Integer.valueOf(soundID))) {
            return 0;
        }
        int streamId = nextStreamId++;
        playing.put(Integer.valueOf(streamId), Integer.valueOf(soundID));
        volumes.put(Integer.valueOf(streamId), Float.valueOf(leftVolume));
        rates.put(Integer.valueOf(streamId), Float.valueOf(rate));
        return streamId;
    }

    public void stop(int streamID) {
        playing.remove(Integer.valueOf(streamID));
        volumes.remove(Integer.valueOf(streamID));
        rates.remove(Integer.valueOf(streamID));
    }

    public void pause(int streamID) {
        if (playing.containsKey(Integer.valueOf(streamID))) {
            volumes.put(Integer.valueOf(streamID), Float.valueOf(0.0f));
        }
    }

    public void resume(int streamID) {
        if (playing.containsKey(Integer.valueOf(streamID)) && !volumes.containsKey(Integer.valueOf(streamID))) {
            volumes.put(Integer.valueOf(streamID), Float.valueOf(1.0f));
        }
    }

    public boolean unload(int soundID) {
        playing.values().remove(Integer.valueOf(soundID));
        return loaded.remove(Integer.valueOf(soundID)) != null;
    }

    public void release() {
        released = true;
        playing.clear();
        loaded.clear();
        volumes.clear();
        rates.clear();
    }

    public void setVolume(int streamID, float leftVolume, float rightVolume) {
        if (playing.containsKey(Integer.valueOf(streamID))) {
            volumes.put(Integer.valueOf(streamID), Float.valueOf(leftVolume));
        }
    }

    public void setRate(int streamID, float rate) {
        if (playing.containsKey(Integer.valueOf(streamID))) {
            rates.put(Integer.valueOf(streamID), Float.valueOf(rate));
        }
    }

    public void setPriority(int streamID, int priority) {}

    public void autoPause() {
        autoPause = true;
    }

    public void autoResume() {
        autoResume = true;
    }

    public void setOnLoadCompleteListener(OnLoadCompleteListener listener) {
        loadListener = listener;
    }

    public void setOnErrorListener(OnErrorListener listener) {
        errorListener = listener;
    }

    public int getMaxStreams() {
        return maxStreams;
    }

    public boolean isAutoPause() {
        return autoPause;
    }

    public boolean isAutoResume() {
        return autoResume;
    }

    public boolean isReleased() {
        return released;
    }

    public int getLoadedCount() {
        return loaded.size();
    }

    public int getPlayingCount() {
        return playing.size();
    }

    public static class Builder {
        private int maxStreams = 1;
        private AudioAttributes audioAttributes;

        public Builder() {}

        public Builder setMaxStreams(int maxStreams) {
            if (maxStreams > 0) {
                this.maxStreams = maxStreams;
            }
            return this;
        }

        public Builder setAudioAttributes(AudioAttributes attributes) {
            this.audioAttributes = attributes;
            return this;
        }

        public SoundPool build() {
            return new SoundPool(this);
        }
    }
}
