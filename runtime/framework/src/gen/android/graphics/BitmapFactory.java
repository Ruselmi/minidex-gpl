package android.graphics;

public class BitmapFactory {
    public static Bitmap decodeByteArray(byte[] data, int offset, int length) {
        return null;
    }

    public static Bitmap decodeByteArray(byte[] data, int offset, int length, Options opts) {
        return null;
    }

    public static Bitmap decodeFile(String pathName) {
        return null;
    }

    public static Bitmap decodeFile(String pathName, Options opts) {
        return null;
    }

    public static Bitmap decodeFileDescriptor(java.io.FileDescriptor fd, Rect outPadding, Options opts) {
        return null;
    }

    public static Bitmap decodeFileDescriptor(java.io.FileDescriptor fd) {
        return null;
    }

    public static Bitmap decodeResource(android.content.res.Resources res, int id) {
        return null;
    }

    public static Bitmap decodeResource(android.content.res.Resources res, int id, Options opts) {
        return null;
    }

    public static Bitmap decodeResourceStream(
            android.content.res.Resources res,
            android.util.TypedValue value,
            java.io.InputStream is,
            Rect pad,
            Options opts) {
        return null;
    }

    public static Bitmap decodeStream(java.io.InputStream is) {
        return null;
    }

    public static Bitmap decodeStream(java.io.InputStream is, Rect outPadding, Options opts) {
        return null;
    }

    public static class Options {
        public boolean inJustDecodeBounds;
        public int inSampleSize;
        public Bitmap.Config inPreferredConfig = Bitmap.Config.ARGB_8888;
        public Bitmap inBitmap;
        public boolean inMutable;
        public boolean inScaled = true;
        public int inDensity;
        public int inTargetDensity;
        public int inScreenDensity;
        public int outWidth;
        public int outHeight;
        public String outMimeType;
        public byte[] inTempStorage;

        public Options() {}

        public void requestCancelDecode() {}
    }
}
