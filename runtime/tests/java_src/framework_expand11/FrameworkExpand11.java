import android.app.Activity;
import android.app.PendingIntent;
import android.content.Context;
import android.graphics.Canvas;
import android.graphics.Matrix;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.RectF;
import android.graphics.drawable.Drawable;
import android.graphics.drawable.LayerDrawable;
import android.net.Uri;
import android.os.Binder;
import android.os.Bundle;
import android.text.SpannableStringBuilder;
import android.view.View;
import android.view.WindowInsets;
import android.widget.ImageView;
import android.widget.ProgressBar;
import android.widget.RemoteViews;
import android.widget.TextView;

public class FrameworkExpand11 {
    public static void main(String[] args) {
        Context ctx = new Context();

        RemoteViews rv = new RemoteViews("pkg.name", 0x7f010001);
        rv.setTextViewText(1, "hello");
        rv.setInt(2, "setMaxLines", 4);
        rv.setProgressBar(3, 10, 50, false);
        rv.setImageViewResource(4, 0);
        rv.setViewVisibility(5, 8);
        System.out.println("rv");

        LayerDrawable ld = new LayerDrawable(new Drawable[0]);
        System.out.println(ld.getNumberOfLayers());
        System.out.println(ld.findDrawableByLayerId(7) == null);
        System.out.println(ld.getId(0));
        System.out.println(ld.setDrawableByLayerId(1, null));
        System.out.println(ld.getLayerInsetLeft(0));

        SpannableStringBuilder ssb = new SpannableStringBuilder("abc");
        System.out.println(ssb.length());
        System.out.println(ssb.getSpanStart(new Object()));
        System.out.println(ssb.toString() == null);

        Path p = new Path(new Path());
        p.rMoveTo(1f, 2f);
        p.rLineTo(3f, 4f);
        System.out.println(p.op(new Path(), null));
        p.computeBounds(new RectF(), true);

        Matrix m = new Matrix();
        System.out.println(m.postRotate(90f, 0f, 0f));
        System.out.println(m.postScale(1f, 1f, 0f, 0f));
        m.setScale(2f, 2f, 0f, 0f);

        Canvas c = new Canvas();
        System.out.println(c.clipPath(p));
        System.out.println(c.getClipBounds(new Rect()));
        System.out.println(c.saveLayerAlpha(0f, 0f, 1f, 1f, 128));

        Paint pt = new Paint();
        System.out.println(pt.hasGlyph("A"));
        pt.setFilterBitmap(true);

        Binder b = new Binder();
        System.out.println(b.onTransact(1, null, null, 0));
        Binder.restoreCallingIdentity(0L);

        Bundle bundle = new Bundle();
        bundle.putAll(new Bundle());
        bundle.putByteArray("k", new byte[] { 1, 2 });
        System.out.println(bundle.getBinder("nope") == null);
        System.out.println(bundle.getByteArray("nope") == null);

        View v = new View(ctx);
        System.out.println(v.requestFocus(0, null));
        System.out.println(v.startNestedScroll(1));
        System.out.println(v.restoreDefaultFocus());
        v.onMeasure(0, 0);

        WindowInsets wi = new WindowInsets(1, 2, 3, 4);
        System.out.println(wi.getStableInsetLeft());
        System.out.println(wi.getStableInsetTop());
        System.out.println(wi.consumeDisplayCutout() == null);
        System.out.println(wi.getDisplayCutout() == null);
        System.out.println(wi.equals(null));
        System.out.println(wi.hashCode());
        System.out.println(wi.isConsumed());

        TextView tv = new TextView(ctx);
        String text = tv.getText();
        System.out.println(text.length());

        ImageView iv = new ImageView(ctx);
        iv.setMaxHeight(10);
        iv.setMaxWidth(20);
        System.out.println(iv.setFrame(0, 0, 1, 1));

        ProgressBar pb = new ProgressBar(ctx);
        pb.setProgress(5, true);
        System.out.println(pb.getProgress());

        Activity act = new Activity();
        System.out.println(act.onCreateView("x", ctx, null) == null);
        act.onRequestPermissionsResult(0, new String[0], new int[0]);

        System.out.println(PendingIntent.getActivity(ctx, 0, null, 0) == null);
        System.out.println(Uri.fromFile(new java.io.File("x")) == null);
    }
}
