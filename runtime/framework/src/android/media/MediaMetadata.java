package android.media;

import android.graphics.Bitmap;

import java.util.HashMap;
import java.util.Set;

public class MediaMetadata {
    public static final String METADATA_KEY_TITLE = "android.media.metadata.TITLE";
    public static final String METADATA_KEY_ARTIST = "android.media.metadata.ARTIST";
    public static final String METADATA_KEY_ALBUM = "android.media.metadata.ALBUM";
    public static final String METADATA_KEY_ALBUM_ARTIST = "android.media.metadata.ALBUM_ARTIST";
    public static final String METADATA_KEY_DURATION = "android.media.metadata.DURATION";
    public static final String METADATA_KEY_TRACK_NUMBER = "android.media.metadata.TRACK_NUMBER";
    public static final String METADATA_KEY_NUM_TRACKS = "android.media.metadata.NUM_TRACKS";
    public static final String METADATA_KEY_DISPLAY_TITLE = "android.media.metadata.DISPLAY_TITLE";
    public static final String METADATA_KEY_DISPLAY_SUBTITLE = "android.media.metadata.DISPLAY_SUBTITLE";
    public static final String METADATA_KEY_DISPLAY_DESCRIPTION = "android.media.metadata.DISPLAY_DESCRIPTION";
    public static final String METADATA_KEY_ALBUM_ART = "android.media.metadata.ALBUM_ART";
    public static final String METADATA_KEY_ART = "android.media.metadata.ART";
    public static final String METADATA_KEY_GENRE = "android.media.metadata.GENRE";
    public static final String METADATA_KEY_YEAR = "android.media.metadata.YEAR";

    private final HashMap<String, Object> values = new HashMap<String, Object>();

    private MediaMetadata() {}

    public boolean containsKey(String key) {
        return values.containsKey(key);
    }

    public String getString(String key) {
        Object value = values.get(key);
        return value instanceof String ? (String) value : null;
    }

    public CharSequence getText(String key) {
        Object value = values.get(key);
        return value instanceof CharSequence ? (CharSequence) value : null;
    }

    public long getLong(String key) {
        Object value = values.get(key);
        if (value instanceof Long) {
            return ((Long) value).longValue();
        }
        if (value instanceof Integer) {
            return ((Integer) value).longValue();
        }
        return 0L;
    }

    public Bitmap getBitmap(String key) {
        Object value = values.get(key);
        return value instanceof Bitmap ? (Bitmap) value : null;
    }

    public Set<String> keySet() {
        return values.keySet();
    }

    public int size() {
        return values.size();
    }

    public static final class Builder {
        private final MediaMetadata metadata = new MediaMetadata();

        public Builder() {}

        public Builder(MediaMetadata source) {
            if (source != null) {
                metadata.values.putAll(source.values);
            }
        }

        public Builder putText(String key, CharSequence value) {
            if (key != null && value != null) {
                metadata.values.put(key, value);
            }
            return this;
        }

        public Builder putString(String key, String value) {
            if (key != null && value != null) {
                metadata.values.put(key, value);
            }
            return this;
        }

        public Builder putLong(String key, long value) {
            if (key != null) {
                metadata.values.put(key, Long.valueOf(value));
            }
            return this;
        }

        public Builder putBitmap(String key, Bitmap value) {
            if (key != null && value != null) {
                metadata.values.put(key, value);
            }
            return this;
        }

        public MediaMetadata build() {
            return metadata;
        }
    }
}
