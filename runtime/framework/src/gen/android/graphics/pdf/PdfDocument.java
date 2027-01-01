package android.graphics.pdf;

public class PdfDocument {
    public PdfDocument() {}
    public void close() {}
    public void finishPage(android.graphics.pdf.PdfDocument.Page p0) {}
    public android.graphics.pdf.PdfDocument.Page startPage(android.graphics.pdf.PdfDocument.PageInfo p0) { return null; }
    public void writeTo(java.io.OutputStream p0) {}
    public static class Page {
        public android.graphics.Canvas getCanvas() { return null; }
    }
    public static class PageInfo {
        public static class Builder {
            public Builder(int p0, int p1, int p2) {}
            public android.graphics.pdf.PdfDocument.PageInfo create() { return null; }
        }
    }
}
