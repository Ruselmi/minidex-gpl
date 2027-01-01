import android.content.Context;
import android.content.SharedPreferences;
import android.content.res.Configuration;
import android.content.res.TypedArray;
import android.graphics.Bitmap;
import android.os.BaseBundle;
import android.os.Bundle;
import android.os.Environment;
import android.text.Editable;
import android.view.Gravity;
import android.view.View;
import android.view.ViewGroup;
import android.widget.AdapterView;

import java.io.File;
import java.nio.ByteBuffer;

public class FrameworkExpand2 {
    public static void main(String[] args) throws Exception {
        System.out.println(ViewGroup.LayoutParams.MATCH_PARENT);
        System.out.println(ViewGroup.LayoutParams.WRAP_CONTENT);
        ViewGroup.LayoutParams lp = new ViewGroup.LayoutParams(100, 200);
        System.out.println(lp.width + "x" + lp.height);
        ViewGroup.LayoutParams lpCopy = new ViewGroup.LayoutParams(lp);
        System.out.println(lpCopy.width + "x" + lpCopy.height);
        ViewGroup.MarginLayoutParams mlp = new ViewGroup.MarginLayoutParams(-1, -2);
        mlp.setMargins(1, 2, 3, 4);
        System.out.println(mlp.leftMargin + "," + mlp.topMargin + "," + mlp.rightMargin + "," + mlp.bottomMargin);

        View view = new View();
        System.out.println(view.getLayoutParams() == null);
        view.setLayoutParams(lp);
        System.out.println(view.getLayoutParams() == lp);
        System.out.println(view.getLayoutParams().width);
        ViewGroup group = new ViewGroup();
        View child = new View();
        group.addView(child, new ViewGroup.LayoutParams(50, 60));
        System.out.println(group.getChildCount());
        System.out.println(child.getLayoutParams().width + "x" + child.getLayoutParams().height);

        System.out.println(Gravity.CENTER);
        System.out.println(Gravity.TOP | Gravity.LEFT);
        System.out.println(Gravity.BOTTOM | Gravity.RIGHT);
        System.out.println(Gravity.NO_GRAVITY);
        System.out.println(Gravity.getAbsoluteGravity(Gravity.START, 1));

        TypedArray ta = new TypedArray(new int[]{10, 20, 30, 40}, new String[]{"alpha", "beta"});
        System.out.println(ta.length());
        System.out.println(ta.getString(0));
        System.out.println(ta.getString(1));
        System.out.println(ta.getString(2) == null);
        System.out.println(ta.getInt(2));
        System.out.println(ta.getInt(9, 77));
        System.out.println((int) ta.getDimension(0));
        System.out.println(ta.getResourceId(3));
        System.out.println(ta.getResourceId(9, 123));
        System.out.println(ta.hasValue(1));
        System.out.println(ta.hasValue(9));
        System.out.println(ta.isRecycled());
        ta.recycle();
        System.out.println(ta.isRecycled());
        TypedArray empty = new TypedArray();
        System.out.println(empty.length());
        System.out.println(empty.getString(0) == null);
        System.out.println(empty.getInt(0, 5));

        Configuration cfg = new Configuration();
        System.out.println(cfg.orientation);
        cfg.orientation = Configuration.ORIENTATION_LANDSCAPE;
        cfg.densityDpi = 320;
        cfg.screenWidthDp = 800;
        cfg.screenHeightDp = 1280;
        System.out.println(cfg.orientation);
        Configuration copy = new Configuration(cfg);
        System.out.println(copy.orientation + ":" + copy.densityDpi);
        System.out.println(copy.screenWidthDp + "x" + copy.screenHeightDp);

        BaseBundle base = new BaseBundle();
        base.putString("name", "minidex");
        base.putInt("count", 42);
        base.putLong("big", 9876543210L);
        base.putBoolean("flag", true);
        base.putStringArray("tags", new String[]{"a", "b"});
        System.out.println(base.getString("name"));
        System.out.println(base.getInt("count"));
        System.out.println(base.getLong("big"));
        System.out.println(base.getBoolean("flag"));
        System.out.println(base.getString("missing", "fallback"));
        System.out.println(base.getInt("missing", -1));
        System.out.println(base.getStringArray("tags").length);
        System.out.println(base.size());
        System.out.println(base.containsKey("count"));
        System.out.println(base.containsKey("nope"));
        base.remove("count");
        System.out.println(base.containsKey("count"));
        System.out.println(base.size());
        BaseBundle baseCopy = new BaseBundle(base);
        System.out.println(baseCopy.getString("name"));
        baseCopy.clear();
        System.out.println(baseCopy.isEmpty());
        System.out.println(base.isEmpty());
        Bundle b = new Bundle();
        b.putString("k", "v");
        System.out.println(b.getString("k"));
        System.out.println(b instanceof BaseBundle);

        System.out.println(Environment.getExternalStorageState());
        System.out.println(Environment.getExternalStorageDirectory() != null);
        System.out.println(Environment.getExternalStorageDirectory().getName());
        System.out.println(Environment.getExternalStorageDirectory().isDirectory());
        System.out.println(Environment.getExternalStorageDirectory().length());
        System.out.println(Environment.getDataDirectory().getName());

        Editable ed = new Editable();
        System.out.println(ed.length());
        ed.append("hello");
        ed.append(' ');
        ed.append("world");
        System.out.println(ed.toString());
        System.out.println(ed.length());
        System.out.println(ed.charAt(0));
        ed.delete(5, 6);
        System.out.println(ed.toString());
        ed.insert(5, " there");
        System.out.println(ed.toString());
        ed.replace(0, 5, "hi");
        System.out.println(ed.toString());
        ed.clear();
        System.out.println(ed.length());
        Editable ed2 = new Editable("seed");
        ed2.append(7);
        System.out.println(ed2.toString());
        System.out.println(ed2.charAt(4));

        AdapterView av = new AdapterView();
        System.out.println(av.getSelectedItemPosition());
        av.setSelection(3);
        System.out.println(av.getSelectedItemPosition());
        final int[] clicked = new int[]{-1, 0, 0};
        av.setOnItemClickListener(new AdapterView.OnItemClickListener() {
            public void onItemClick(AdapterView parent, View view, int position, long id) {
                clicked[0] = position;
                clicked[1] = (int) id;
                clicked[2] = 1;
            }
        });
        View item = new View();
        System.out.println(av.performItemClick(item, 2, 99L));
        System.out.println(clicked[0]);
        System.out.println(clicked[1]);
        System.out.println(clicked[2]);
        av.addView(item);
        System.out.println(av.getCount());

        Bitmap bm = Bitmap.createBitmap(4, 5);
        System.out.println(bm.width() + "x" + bm.getHeight());
        System.out.println(bm.getWidth());
        bm.setPixel(1, 2, 0x11223344);
        System.out.println(bm.getPixel(1, 2));
        System.out.println(bm.getPixel(9, 9));
        System.out.println(bm.isRecycled());
        bm.recycle();
        System.out.println(bm.isRecycled());
        Bitmap bm2 = Bitmap.createBitmap(2, 2, Bitmap.Config.ARGB_8888);
        System.out.println(bm2.getConfig() == Bitmap.Config.ARGB_8888);
        Bitmap bm3 = Bitmap.createBitmap(new int[]{1, 2, 3, 4, 5, 6}, 3, 2, Bitmap.Config.RGB_565);
        System.out.println(bm3.getPixel(1, 1));
        System.out.println(bm3.width() + "x" + bm3.height());

        Context ctx = new Context();
        SharedPreferences prefs = ctx.getSharedPreferences("settings", Context.MODE_PRIVATE);
        SharedPreferences prefs2 = ctx.getSharedPreferences("settings", 0);
        System.out.println(prefs == prefs2);
        final String[] changedKey = new String[]{null};
        SharedPreferences.OnSharedPreferenceChangeListener listener =
                new SharedPreferences.OnSharedPreferenceChangeListener() {
                    public void onSharedPreferenceChanged(SharedPreferences sp, String key) {
                        changedKey[0] = key;
                    }
                };
        prefs.registerOnSharedPreferenceChangeListener(listener);
        System.out.println(prefs.getString("name", "none"));
        System.out.println(prefs.getInt("count", -1));
        boolean committed = prefs.edit()
                .putString("name", "minidex")
                .putInt("count", 42)
                .putLong("big", 123456789012L)
                .putFloat("ratio", 1.5f)
                .putBoolean("flag", true)
                .commit();
        System.out.println(committed);
        System.out.println(prefs.getString("name", "none"));
        System.out.println(prefs.getInt("count", -1));
        System.out.println(prefs.getLong("big", 0L));
        System.out.println((int) (prefs.getFloat("ratio", 0f) * 10));
        System.out.println(prefs.getBoolean("flag", false));
        System.out.println(prefs.contains("name"));
        System.out.println(prefs.contains("missing"));
        System.out.println(changedKey[0]);
        System.out.println(prefs.getAll().size());
        prefs.edit().remove("count").apply();
        System.out.println(prefs.contains("count"));
        System.out.println(prefs.getInt("count", -1));
        prefs.edit().clear().apply();
        System.out.println(prefs.getAll().size());
        System.out.println(prefs.getString("name", "none"));
        prefs.unregisterOnSharedPreferenceChangeListener(listener);
        SharedPreferences other = ctx.getSharedPreferences("other", 0);
        System.out.println(other == prefs);
        System.out.println(other.getString("name", "none"));

        File f = new File("/minidex_fixture_dir/sub/file.txt");
        System.out.println(f.getName());
        System.out.println(f.exists());
        System.out.println(f.isDirectory());
        System.out.println(f.length());
        System.out.println(new File("").mkdirs());
        File rel = new File("relative.txt");
        System.out.println(rel.getPath());
        System.out.println(rel.getName());
        System.out.println(rel.getParent() == null);
        System.out.println(rel.exists());
        System.out.println(rel.toString());
        File joined = new File("/a", "b");
        System.out.println(joined.getName());
        File nested = new File(new File("/a/b"), "c");
        System.out.println(nested.getName());
        System.out.println(f.equals(new File("/minidex_fixture_dir/sub/file.txt")));
        System.out.println(f.equals(rel));
        System.out.println(f.hashCode() == new File("/minidex_fixture_dir/sub/file.txt").hashCode());

        ByteBuffer buf = ByteBuffer.allocate(16);
        System.out.println(buf.capacity());
        System.out.println(buf.position() + ":" + buf.limit() + ":" + buf.remaining());
        buf.putInt(0x01020304);
        buf.put((byte) 0x7f);
        System.out.println(buf.position());
        System.out.println(buf.remaining());
        System.out.println(buf.hasRemaining());
        buf.flip();
        System.out.println(buf.position() + ":" + buf.limit() + ":" + buf.remaining());
        System.out.println(buf.getInt());
        System.out.println(buf.get());
        System.out.println(buf.remaining());
        System.out.println(buf.hasRemaining());
        buf.clear();
        System.out.println(buf.position() + ":" + buf.limit());
        buf.putInt(0, 0x0a0b0c0d);
        System.out.println(buf.getInt(0));
        System.out.println(buf.getInt(0) == 0x0a0b0c0d);
        ByteBuffer wrapped = ByteBuffer.wrap(new byte[]{1, 2, 3, 4});
        System.out.println(wrapped.limit());
        System.out.println(wrapped.getInt());
        byte[] array = wrapped.array();
        System.out.println(array.length);
        wrapped.clear();
        wrapped.put(1, (byte) 9);
        System.out.println(wrapped.get(1));
        System.out.println(wrapped.getShort(0));
        ByteBuffer dup = wrapped.duplicate();
        dup.position(2);
        System.out.println(dup.get() + ":" + wrapped.position());
        ByteBuffer sliced = wrapped.slice();
        System.out.println(sliced.remaining());
        ByteBuffer putBytes = ByteBuffer.allocate(4);
        putBytes.put(new byte[]{(byte) 10, (byte) 20});
        System.out.println(putBytes.position());
        putBytes.flip();
        byte[] got = new byte[2];
        putBytes.get(got);
        System.out.println(got[0] + ":" + got[1]);
        ByteBuffer longs = ByteBuffer.allocate(8);
        longs.putLong(1234567890123L);
        longs.flip();
        System.out.println(longs.getLong());
        ByteBuffer copyBuf = ByteBuffer.wrap(new byte[]{5, 6, 7});
        copyBuf.put(new byte[]{8, 9}, 0, 2);
        copyBuf.flip();
        byte[] out2 = new byte[3];
        copyBuf.get(out2, 0, 2);
        System.out.println(out2[0] + ":" + out2[1] + ":" + out2[2]);
    }
}
