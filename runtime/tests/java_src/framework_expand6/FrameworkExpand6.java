import android.content.Context;
import android.content.pm.ApplicationInfo;
import android.content.pm.FeatureInfo;
import android.content.pm.InstallSourceInfo;
import android.content.pm.PackageInfo;
import android.content.pm.PackageManager;
import android.content.pm.Signature;
import android.content.res.ColorStateList;
import android.content.res.Configuration;
import android.content.res.Resources;
import android.content.res.TypedArray;
import android.graphics.Matrix;
import android.os.Build;
import android.os.Bundle;
import android.os.Parcel;
import android.text.TextUtils;
import android.util.Log;
import android.util.TypedValue;
import android.view.View;
import android.view.ViewPropertyAnimator;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

public class FrameworkExpand6 {
    static String joinInts(int[] v) {
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < v.length; i++) {
            if (i > 0) {
                sb.append(',');
            }
            sb.append(v[i]);
        }
        return sb.toString();
    }

    public static void main(String[] args) {
        Context ctx = new Context();

        // ColorStateList
        ColorStateList flat = ColorStateList.valueOf(0xff112233);
        System.out.println(flat.getDefaultColor());
        System.out.println(flat.isStateful());
        int[][] states = new int[][] { new int[] { 16842912 }, new int[0] };
        int[] colors = new int[] { 0xffff0000, 0xff00ff00 };
        ColorStateList stateful = new ColorStateList(states, colors);
        System.out.println(stateful.isStateful());
        System.out.println(stateful.getColorForState(new int[] { 16842912 }, 0));
        System.out.println(stateful.getColorForState(new int[0], 0));
        System.out.println(stateful.getColorForState(new int[] { 99 }, 7));
        System.out.println(stateful.getDefaultColor());
        ColorStateList faded = stateful.withAlpha(128);
        System.out.println(faded.getColorForState(new int[] { 16842912 }, 0));

        // TextUtils
        System.out.println(TextUtils.isEmpty((CharSequence) null));
        System.out.println(TextUtils.isEmpty((CharSequence) ""));
        System.out.println(TextUtils.isEmpty((CharSequence) "x"));
        System.out.println(TextUtils.equals((CharSequence) "ab", (CharSequence) "ab"));
        System.out.println(TextUtils.equals((CharSequence) "ab", (CharSequence) "ac"));
        System.out.println(TextUtils.getTrimmedLength("  ab  "));
        System.out.println(TextUtils.concat("a", "b", "c"));
        java.util.ArrayList<String> items = new java.util.ArrayList<String>();
        items.add("x");
        items.add("y");
        items.add("z");
        System.out.println(TextUtils.join("-", items));
        System.out.println(TextUtils.join(":", new Object[] { "p", "q" }));
        String[] parts = TextUtils.split("a,b,c", ",");
        System.out.println(parts.length + ":" + parts[1]);
        System.out.println(TextUtils.substring("abcdef", 1, 4));

        // Log
        System.out.println(Log.isLoggable("Tag", Log.INFO));
        System.out.println(Log.getStackTraceString(null).length());

        // Parcel
        Parcel p = Parcel.obtain();
        p.writeNoException();
        System.out.println(p.readStrongBinder() == null);
        p.writeInterfaceToken("com.example.I");
        p.enforceInterface("com.example.I");
        System.out.println(p.dataAvail());
        p.readException();
        p.writeStrongBinder(null);
        p.writeSerializable(null);
        System.out.println(p.readSerializable() == null);
        System.out.println(p.readArrayList(null).size());
        System.out.println(p.createTypedArrayList(null).size());

        // Build
        System.out.println(Build.BOARD + "/" + Build.HARDWARE + "/" + Build.TAGS);
        System.out.println(Build.CPU_ABI + "/" + Build.BOOTLOADER + "/" + Build.SOC_MODEL);
        System.out.println(Build.SUPPORTED_ABIS.length + ":" + Build.SUPPORTED_ABIS[0]);
        System.out.println(Build.VERSION.SDK_INT + ":" + Build.VERSION.RELEASE);
        System.out.println(Build.VERSION_CODES.CINNAMON_BUN + ":" + Build.VERSION_CODES.TIRAMISU);

        // Configuration
        Configuration cfg = new Configuration();
        cfg.mcc = 310;
        cfg.mnc = 260;
        cfg.colorMode = 3;
        cfg.touchscreen = Configuration.TOUCHSCREEN_FINGER;
        System.out.println(cfg.mcc + ":" + cfg.mnc + ":" + cfg.colorMode + ":" + cfg.touchscreen);
        System.out.println(cfg.orientation + ":" + cfg.densityDpi);
        System.out.println(cfg.fontScale);
        System.out.println(Configuration.UI_MODE_NIGHT_YES + ":" + Configuration.SCREENLAYOUT_SIZE_NORMAL);
        Configuration copy = new Configuration(cfg);
        System.out.println(copy.mcc + ":" + copy.mnc);
        copy.setTo(new Configuration());
        System.out.println(copy.mcc + ":" + copy.colorMode);

        // LayoutParams
        LinearLayout.LayoutParams llp = new LinearLayout.LayoutParams(100, 50);
        llp.weight = 1.5f;
        llp.gravity = 17;
        llp.leftMargin = 4;
        System.out.println(llp.width + "x" + llp.height + " g=" + llp.gravity + " m=" + llp.leftMargin);
        System.out.println(llp.weight);
        LinearLayout.LayoutParams llp2 = new LinearLayout.LayoutParams(llp);
        System.out.println(llp2.gravity + ":" + llp2.width);
        System.out.println(llp2.weight);
        LinearLayout.LayoutParams llp3 = new LinearLayout.LayoutParams(10, 20, 2.5f);
        System.out.println(llp3.height);
        System.out.println(llp3.weight);
        FrameLayout.LayoutParams flp = new FrameLayout.LayoutParams(30, 40, 5);
        System.out.println(flp.width + "x" + flp.height + " g=" + flp.gravity);
        ViewGroupLayoutCheck(ctx, llp, flp);

        // View additions
        View v = new View(ctx);
        v.setMeasuredDimension(30, 40);
        System.out.println(v.getMeasuredWidth() + "x" + v.getMeasuredHeight());
        v.measure(View.MeasureSpec.makeMeasureSpec(200, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(100, View.MeasureSpec.AT_MOST));
        System.out.println(v.getMeasuredWidth() + "x" + v.getMeasuredHeight());
        v.setAlpha(0.5f);
        System.out.println(v.getAlpha());
        v.setTranslationY(3.0f);
        v.setTranslationX(2.0f);
        System.out.println(v.getTranslationX());
        System.out.println(v.getTranslationY());
        v.setTag(7, "seven");
        System.out.println(v.getTag(7) + ":" + (v.getTag(8) == null));
        v.setContentDescription("desc");
        System.out.println(v.getContentDescription());
        System.out.println(v.getResources() != null);
        System.out.println(v.getScrollX() + ":" + v.getScrollY());
        System.out.println(View.combineMeasuredStates(1, 2));
        System.out.println(View.resolveSize(50, View.MeasureSpec.makeMeasureSpec(80, View.MeasureSpec.AT_MOST)));
        System.out.println(View.generateViewId());
        ViewPropertyAnimator anim = v.animate();
        System.out.println(anim != null);
        anim.alpha(0.25f);
        System.out.println(v.getAlpha());
        anim.translationX(9.0f);
        System.out.println(v.getTranslationX());
        System.out.println(anim.setDuration(500).getDuration());
        anim.setListener(null);
        anim.cancel();

        // Context / Resources / TypedArray
        TypedArray ta = ctx.obtainStyledAttributes(new int[] { 1, 2 });
        System.out.println(ta != null);
        Resources res = ctx.getResources();
        System.out.println(res.getDimensionPixelOffset(1));
        System.out.println(res.getBoolean(1));
        System.out.println(res.getIdentifier("a", "b", "c"));
        System.out.println(res.getInteger(1));
        System.out.println(res.getStringArray(1).length);
        Resources.Theme theme = res.newTheme();
        System.out.println(theme != null);
        System.out.println(theme.getColor(1, 42));
        System.out.println(res.getColorStateList(1).getDefaultColor());
        System.out.println(ctx.getTheme() != null);
        System.out.println(ctx.isRestricted());
        System.out.println(ctx.getMainLooper() != null);

        // PackageManager / pm types
        PackageManager pm = ctx.getPackageManager();
        System.out.println(pm.getPackageInstaller() != null);
        InstallSourceInfo isi = pm.getInstallSourceInfo("pkg.orig");
        System.out.println(isi.getOriginatingPackageName());
        PackageInfo pi = new PackageInfo("pkg.a");
        pi.installLocation = 1;
        pi.reqFeatures = new FeatureInfo[0];
        pi.activities = new android.content.pm.ActivityInfo[0];
        System.out.println(pi.installLocation + ":" + pi.reqFeatures.length + ":" + pi.activities.length);
        ApplicationInfo ai = new ApplicationInfo("pkg.a");
        ai.metaData = new Bundle();
        ai.nativeLibraryDir = "/lib";
        System.out.println(ai.nativeLibraryDir + ":" + (ai.metaData != null));
        Signature s1 = new Signature(new byte[] { 1, 2, 3 });
        Signature s2 = new Signature(new byte[] { 1, 2, 3 });
        Signature s3 = new Signature(new byte[] { 1, 2 });
        System.out.println(s1.equals(s2) + ":" + s1.equals(s3) + ":" + s1.hashCode());

        // Matrix
        Matrix m = new Matrix();
        m.setTranslate(1.0f, 2.0f);
        float[] pts = new float[] { 3.0f, 4.0f };
        m.mapPoints(pts);
        System.out.println(pts[0]);
        System.out.println(pts[1]);
        m.setScale(2.0f, 3.0f);
        pts = new float[] { 1.0f, 1.0f };
        m.mapPoints(pts);
        System.out.println(pts[0]);
        System.out.println(pts[1]);
        System.out.println(m.isIdentity());

        // TypedValue
        TypedValue tv = new TypedValue();
        tv.type = TypedValue.TYPE_INT_DEC;
        tv.data = 7;
        System.out.println(tv.type + ":" + tv.data);
        android.util.DisplayMetrics dm = new android.util.DisplayMetrics();
        System.out.println(TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_DIP, 2.0f, dm));
        System.out.println(TypedValue.applyDimension(TypedValue.COMPLEX_UNIT_PX, 3.0f, dm));

        // TextView
        TextView text = new TextView(ctx);
        text.setText("hello");
        CharSequence cs = text.getText();
        System.out.println(cs);
        text.setTextColor(ColorStateList.valueOf(0xff010203));
        System.out.println(text.getCurrentTextColor());
        System.out.println(text.getTextColors().getDefaultColor());
        text.setTextSize(20.0f);
        System.out.println(text.getTextSize());
        System.out.println(text.getPaint() != null);
        text.setInputType(1);
        System.out.println(text.getInputType());
        System.out.println(text.length());
        System.out.println(text.getLineCount());
        text.setLineSpacing(2.0f, 1.5f);
        System.out.println(text.getLineSpacingExtra());
        System.out.println(text.getLineSpacingMultiplier());
        System.out.println(text.getCompoundDrawables().length);

        System.out.println("end");
    }

    static void ViewGroupLayoutCheck(Context ctx, LinearLayout.LayoutParams llp, FrameLayout.LayoutParams flp) {
        LinearLayout ll = new LinearLayout(ctx);
        View child = new View(ctx);
        ll.addView(child, llp);
        System.out.println(child.getLayoutParams() == llp);
        System.out.println(joinInts(new int[] { llp.width, llp.height }));
        FrameLayout fl = new FrameLayout(ctx);
        View child2 = new View(ctx);
        fl.addView(child2, flp);
        System.out.println(child2.getLayoutParams() == flp);
        System.out.println(fl.getChildCount() + ":" + ll.getChildCount());
    }
}
