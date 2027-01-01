package android.content;

public class ClipData {
    public ClipData(android.content.ClipDescription p0, android.content.ClipData.Item p1) {}
    public android.content.ClipDescription getDescription() { return null; }
    public android.content.ClipData.Item getItemAt(int p0) { return null; }
    public int getItemCount() { return 0; }
    public static android.content.ClipData newIntent(java.lang.CharSequence p0, android.content.Intent p1) { return null; }
    public static android.content.ClipData newPlainText(java.lang.CharSequence p0, java.lang.CharSequence p1) { return null; }
    public static class Item {
        public Item(android.net.Uri p0) {}
        public java.lang.CharSequence coerceToStyledText(android.content.Context p0) { return null; }
        public java.lang.CharSequence coerceToText(android.content.Context p0) { return null; }
    }
}
