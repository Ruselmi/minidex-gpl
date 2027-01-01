import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Rect;
import android.graphics.RectF;

public class M4Graphics {
    static String hx(int c) {
        return Integer.toHexString(c);
    }

    static String glyphRow(Bitmap bmp, int y, int x0, int width) {
        StringBuilder sb = new StringBuilder();
        for (int x = 0; x < width; x++) {
            sb.append(bmp.getPixel(x0 + x, y) == 0xFF000000 ? '#' : '.');
        }
        return sb.toString();
    }

    static int countColor(Bitmap bmp, int color) {
        int n = 0;
        for (int y = 0; y < bmp.getHeight(); y++) {
            for (int x = 0; x < bmp.getWidth(); x++) {
                if (bmp.getPixel(x, y) == color) {
                    n++;
                }
            }
        }
        return n;
    }

    public static void main(String[] args) {
        System.out.println("colors");
        System.out.println(hx(Color.parseColor("#112233")));
        System.out.println(hx(Color.parseColor("#80AABBCC")));
        System.out.println(hx(Color.rgb(1, 2, 3)) + "," + hx(Color.argb(4, 5, 6, 7)));
        float[] hsv = new float[3];
        Color.colorToHSV(0xFFFF0000, hsv);
        System.out.println((int) (hsv[0] + 0.5f) + ":" + (int) (hsv[1] * 100f + 0.5f) + ":" + (int) (hsv[2] * 100f + 0.5f));
        Color.colorToHSV(0xFF00FF00, hsv);
        System.out.println((int) (hsv[0] + 0.5f) + ":" + (int) (hsv[1] * 100f + 0.5f) + ":" + (int) (hsv[2] * 100f + 0.5f));
        Color.colorToHSV(0xFF336699, hsv);
        System.out.println((int) (hsv[0] + 0.5f) + ":" + (int) (hsv[1] * 100f + 0.5f) + ":" + (int) (hsv[2] * 100f + 0.5f));
        System.out.println(hx(Color.HSVToColor(hsv)));

        System.out.println("bitmap");
        Bitmap bmp = Bitmap.createBitmap(16, 12);
        System.out.println(bmp.getWidth() + "x" + bmp.getHeight() + ":" + bmp.isRecycled() + ":" + (bmp.getPixel(0, 0) == 0));
        bmp.setPixel(3, 4, 0xFF010203);
        System.out.println(hx(bmp.getPixel(3, 4)) + ":" + hx(bmp.getPixel(99, 99)) + ":" + hx(bmp.getPixel(-1, 0)));
        bmp.eraseColor(0xFF101010);
        System.out.println(hx(bmp.getPixel(0, 0)) + ":" + hx(bmp.getPixel(15, 11)));
        System.out.println(bmp.getRowBytes() + ":" + bmp.getAllocationByteCount() + ":" + bmp.hasAlpha());

        int[] seed = new int[] {0xFFFF0000, 0xFF00FF00, 0xFF0000FF, 0xFFFFFFFF, 0xFF000000, 0xFF888888};
        Bitmap ab = Bitmap.createBitmap(seed, 3, 2, Bitmap.Config.ARGB_8888);
        System.out.println(hx(ab.getPixel(0, 0)) + "," + hx(ab.getPixel(2, 1)));
        int[] readback = new int[4];
        ab.getPixels(readback, 0, 2, 1, 0, 2, 2);
        System.out.println(hx(readback[0]) + "," + hx(readback[1]) + "," + hx(readback[2]) + "," + hx(readback[3]));
        ab.setPixels(new int[] {0xFF0000AA, 0xFF00AA00}, 0, 1, 0, 1, 2, 1);
        System.out.println(hx(ab.getPixel(0, 1)) + "," + hx(ab.getPixel(1, 1)) + "," + hx(ab.getPixel(2, 1)));

        Bitmap copy = Bitmap.createBitmap(ab);
        copy.setPixel(0, 0, 0xFF123456);
        System.out.println(hx(ab.getPixel(0, 0)) + ":" + hx(copy.getPixel(0, 0)) + ":" + copy.getWidth() + "x" + copy.getHeight());

        Bitmap small = Bitmap.createBitmap(2, 2);
        small.setPixel(0, 0, 0xFF111111);
        small.setPixel(1, 0, 0xFF222222);
        small.setPixel(0, 1, 0xFF333333);
        small.setPixel(1, 1, 0xFF444444);
        Bitmap scaled = Bitmap.createScaledBitmap(small, 4, 4, false);
        System.out.println(hx(scaled.getPixel(0, 0)) + "," + hx(scaled.getPixel(1, 1)) + "," + hx(scaled.getPixel(2, 1)) + "," + hx(scaled.getPixel(3, 3)));
        Bitmap recycled = Bitmap.createBitmap(2, 2);
        recycled.recycle();
        System.out.println(recycled.isRecycled());

        System.out.println("fill");
        Bitmap b = Bitmap.createBitmap(16, 16);
        Canvas c = new Canvas(b);
        Paint p = new Paint();
        p.setColor(0xFF0000FF);
        c.drawColor(Color.WHITE);
        System.out.println(hx(b.getPixel(0, 0)) + ":" + hx(b.getPixel(15, 15)));
        c.drawRect(2f, 2f, 8f, 8f, p);
        System.out.println(hx(b.getPixel(1, 1)) + ":" + hx(b.getPixel(2, 2)) + ":" + hx(b.getPixel(7, 7)) + ":" + hx(b.getPixel(8, 8)));
        c.drawRect(new Rect(10, 2, 14, 6), p);
        c.drawRect(new RectF(10f, 8f, 14f, 12f), p);
        System.out.println(hx(b.getPixel(10, 2)) + ":" + hx(b.getPixel(13, 5)) + ":" + hx(b.getPixel(13, 11)) + ":" + hx(b.getPixel(14, 11)) + ":" + hx(b.getPixel(14, 5)));
        c.drawARGB(255, 0, 255, 0);
        System.out.println(hx(b.getPixel(0, 0)));
        c.drawColor(Color.WHITE);
        c.drawRGB(0, 0, 255);
        System.out.println(hx(b.getPixel(8, 8)));

        System.out.println("stroke");
        b.eraseColor(Color.WHITE);
        p.setStyle(Paint.Style.STROKE);
        c.drawRect(2f, 2f, 8f, 8f, p);
        System.out.println(hx(b.getPixel(1, 1)) + ":" + hx(b.getPixel(2, 2)) + ":" + hx(b.getPixel(1, 3)) + ":" + hx(b.getPixel(7, 7)) + ":" + hx(b.getPixel(8, 8)) + ":" + hx(b.getPixel(3, 1)) + ":" + hx(b.getPixel(3, 7)));

        System.out.println("line");
        b.eraseColor(Color.WHITE);
        p.setStyle(Paint.Style.FILL);
        c.drawLine(1f, 5f, 10f, 5f, p);
        System.out.println(hx(b.getPixel(0, 5)) + ":" + hx(b.getPixel(1, 5)) + ":" + hx(b.getPixel(5, 5)) + ":" + hx(b.getPixel(10, 5)) + ":" + hx(b.getPixel(11, 5)) + ":" + hx(b.getPixel(5, 4)) + ":" + hx(b.getPixel(5, 6)));
        b.eraseColor(Color.WHITE);
        c.drawLine(0f, 0f, 5f, 5f, p);
        System.out.println(hx(b.getPixel(0, 0)) + ":" + hx(b.getPixel(3, 3)) + ":" + hx(b.getPixel(5, 5)) + ":" + hx(b.getPixel(4, 2)));
        b.eraseColor(Color.WHITE);
        p.setStrokeWidth(4f);
        c.drawLine(2f, 8f, 12f, 8f, p);
        System.out.println(hx(b.getPixel(5, 6)) + ":" + hx(b.getPixel(5, 7)) + ":" + hx(b.getPixel(5, 8)) + ":" + hx(b.getPixel(5, 9)) + ":" + hx(b.getPixel(5, 10)) + ":" + hx(b.getPixel(5, 5)));
        p.setStrokeWidth(0f);

        System.out.println("circle");
        b.eraseColor(Color.WHITE);
        c.drawCircle(8f, 8f, 4f, p);
        System.out.println(hx(b.getPixel(8, 8)) + ":" + hx(b.getPixel(8, 4)) + ":" + hx(b.getPixel(8, 3)) + ":" + hx(b.getPixel(4, 8)) + ":" + hx(b.getPixel(11, 8)) + ":" + hx(b.getPixel(12, 8)));
        b.eraseColor(Color.WHITE);
        p.setStyle(Paint.Style.STROKE);
        p.setStrokeWidth(2f);
        c.drawCircle(8f, 8f, 4f, p);
        System.out.println(hx(b.getPixel(8, 8)) + ":" + hx(b.getPixel(8, 4)) + ":" + hx(b.getPixel(8, 3)) + ":" + hx(b.getPixel(4, 8)) + ":" + hx(b.getPixel(8, 5)));
        p.setStrokeWidth(0f);
        p.setStyle(Paint.Style.FILL);

        System.out.println("round");
        b.eraseColor(Color.WHITE);
        p.setColor(Color.GREEN);
        c.drawRoundRect(new RectF(2f, 2f, 12f, 10f), 3f, 3f, p);
        System.out.println(hx(b.getPixel(2, 2)) + ":" + hx(b.getPixel(3, 3)) + ":" + hx(b.getPixel(7, 5)) + ":" + hx(b.getPixel(2, 6)) + ":" + hx(b.getPixel(11, 9)));
        p.setColor(Color.BLUE);
        c.drawOval(new RectF(2f, 2f, 12f, 10f), p);
        System.out.println(hx(b.getPixel(7, 5)) + ":" + hx(b.getPixel(2, 2)) + ":" + hx(b.getPixel(7, 2)) + ":" + hx(b.getPixel(2, 5)) + ":" + hx(b.getPixel(11, 5)));

        System.out.println("transform");
        b.eraseColor(Color.WHITE);
        p.setColor(0xFF0000FF);
        c.save();
        c.translate(3f, 2f);
        c.drawRect(0f, 0f, 4f, 4f, p);
        c.restore();
        System.out.println(hx(b.getPixel(2, 2)) + ":" + hx(b.getPixel(3, 2)) + ":" + hx(b.getPixel(6, 5)) + ":" + hx(b.getPixel(7, 5)) + ":" + hx(b.getPixel(3, 6)));
        b.eraseColor(Color.WHITE);
        c.save();
        c.scale(2f, 2f);
        c.drawRect(0f, 0f, 4f, 3f, p);
        c.restore();
        System.out.println(hx(b.getPixel(0, 0)) + ":" + hx(b.getPixel(7, 5)) + ":" + hx(b.getPixel(8, 6)) + ":" + hx(b.getPixel(4, 6)));
        b.eraseColor(Color.WHITE);
        c.save();
        c.scale(2f, 2f, 4f, 4f);
        c.drawRect(4f, 4f, 5f, 5f, p);
        c.restore();
        System.out.println(hx(b.getPixel(4, 4)) + ":" + hx(b.getPixel(5, 5)) + ":" + hx(b.getPixel(6, 6)) + ":" + hx(b.getPixel(6, 4)) + ":" + hx(b.getPixel(7, 7)));

        System.out.println("clip");
        b.eraseColor(Color.WHITE);
        c.save();
        boolean clipped = c.clipRect(0f, 0f, 4f, 4f);
        c.drawColor(Color.BLACK);
        boolean emptyClip = c.clipRect(100f, 100f, 120f, 120f);
        System.out.println(clipped + ":" + emptyClip + ":" + c.getSaveCount());
        System.out.println(hx(b.getPixel(0, 0)) + ":" + hx(b.getPixel(3, 3)) + ":" + hx(b.getPixel(4, 4)) + ":" + hx(b.getPixel(0, 4)));
        c.restore();
        System.out.println(hx(b.getPixel(0, 0)) + ":" + hx(b.getPixel(0, 4)) + ":" + c.getSaveCount());
        c.save();
        c.clipRect(new Rect(2, 2, 5, 5));
        c.drawColor(Color.RED);
        c.restore();
        System.out.println(hx(b.getPixel(2, 2)) + ":" + hx(b.getPixel(4, 4)) + ":" + hx(b.getPixel(5, 5)));
        c.save();
        c.save();
        c.restore();
        System.out.println(c.getSaveCount());
        c.restoreToCount(0);
        System.out.println(c.getSaveCount());

        System.out.println("alpha");
        b.eraseColor(Color.WHITE);
        p.setStyle(Paint.Style.FILL);
        p.setColor(0xFF0000FF);
        p.setAlpha(128);
        c.drawRect(0f, 0f, 4f, 4f, p);
        System.out.println(hx(b.getPixel(0, 0)));
        p.setAlpha(255);
        p.setColor(0x80000000);
        c.drawRect(0f, 0f, 4f, 4f, p);
        System.out.println(hx(b.getPixel(0, 0)));
        b.eraseColor(0xFF00FF00);
        p.setColor(0xFFFF0000);
        p.setAlpha(64);
        c.drawRect(0f, 0f, 1f, 1f, p);
        System.out.println(hx(b.getPixel(0, 0)));
        p.setAlpha(255);
        p.setColor(0xFF0000FF);
        c.drawRect(0f, 0f, 1f, 1f, p);
        System.out.println(hx(b.getPixel(0, 0)) + ":" + hx(b.getPixel(1, 1)));

        System.out.println("text");
        Bitmap tb = Bitmap.createBitmap(40, 12);
        Canvas tc = new Canvas(tb);
        tc.drawColor(Color.WHITE);
        Paint tp = new Paint();
        tp.setColor(Color.BLACK);
        tp.setTextSize(7f);
        tc.drawText("A", 1f, 8f, tp);
        for (int y = 1; y <= 7; y++) {
            System.out.println(glyphRow(tb, y, 1, 5));
        }
        System.out.println(hx(tb.getPixel(0, 1)) + ":" + hx(tb.getPixel(1, 0)) + ":" + hx(tb.getPixel(6, 1)));
        tb.eraseColor(Color.WHITE);
        tp.setTextSize(14f);
        tc.drawText("7", 0f, 14f, tp);
        System.out.println(countColor(tb, 0xFF000000));
        tp.setTextSize(7f);
        tp.setTextAlign(Paint.Align.CENTER);
        tb.eraseColor(Color.WHITE);
        tc.drawText("AA", 10f, 8f, tp);
        System.out.println(countColor(tb, 0xFF000000) + ":" + (int) tp.measureText("AA"));
        tp.setTextAlign(Paint.Align.LEFT);
        tp.setColor(0xFFFF0000);
        System.out.println((int) tp.measureText("abc"));
    }
}
