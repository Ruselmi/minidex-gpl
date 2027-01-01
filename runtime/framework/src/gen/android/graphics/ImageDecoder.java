package android.graphics;

public class ImageDecoder {
    public static android.graphics.ImageDecoder.Source createSource(java.nio.ByteBuffer p0) { return null; }
    public static android.graphics.Bitmap decodeBitmap(android.graphics.ImageDecoder.Source p0, android.graphics.ImageDecoder.OnHeaderDecodedListener p1) { return null; }
    public static android.graphics.drawable.Drawable decodeDrawable(android.graphics.ImageDecoder.Source p0, android.graphics.ImageDecoder.OnHeaderDecodedListener p1) { return null; }
    public void setAllocator(int p0) {}
    public void setMemorySizePolicy(int p0) {}
    public void setOnPartialImageListener(android.graphics.ImageDecoder.OnPartialImageListener p0) {}
    public void setTargetColorSpace(android.graphics.ColorSpace p0) {}
    public void setTargetSize(int p0, int p1) {}
    public static class ImageInfo {
        public android.graphics.ColorSpace getColorSpace() { return null; }
        public android.util.Size getSize() { return null; }
    }
    public static class OnHeaderDecodedListener {
    }
    public static class OnPartialImageListener {
    }
    public static class Source {
    }
}
