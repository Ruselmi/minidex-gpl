import android.animation.ValueAnimator;
import android.app.Activity;
import android.content.ContentResolver;
import android.content.ContentValues;
import android.content.Context;
import android.database.Cursor;
import android.graphics.Bitmap;
import android.graphics.Canvas;
import android.graphics.Color;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.RectF;
import android.net.Uri;
import android.os.Bundle;
import android.os.Parcel;
import android.os.Parcelable;
import android.util.Pair;
import android.util.SparseArray;
import android.util.SparseBooleanArray;
import android.util.SparseIntArray;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.animation.LinearInterpolator;
import android.view.inputmethod.InputMethodManager;
import android.widget.Toolbar;

import java.io.Serializable;
import java.util.ArrayList;

public class AndroidSurface {
    static class Item implements Parcelable {
        String name;

        Item(String name) {
            this.name = name;
        }

        public int describeContents() {
            return 0;
        }

        public void writeToParcel(Parcel dest, int flags) {
            dest.writeString(name);
        }
    }

    static class Tag implements Serializable {
        String name;

        Tag(String name) {
            this.name = name;
        }
    }

    static class Upd implements ValueAnimator.AnimatorUpdateListener {
        public void onAnimationUpdate(ValueAnimator a) {
            System.out.println("upd:" + ((Integer) a.getAnimatedValue()).intValue());
        }
    }

    static class FakeCursor implements Cursor {
        int pos = -1;
        boolean closed;

        public int getCount() {
            return 2;
        }

        public int getPosition() {
            return pos;
        }

        public boolean move(int offset) {
            return moveToPosition(pos + offset);
        }

        public boolean moveToPosition(int position) {
            if (position < 0) {
                pos = -1;
                return false;
            }
            if (position >= 2) {
                pos = 2;
                return false;
            }
            pos = position;
            return true;
        }

        public boolean moveToFirst() {
            return moveToPosition(0);
        }

        public boolean moveToLast() {
            return moveToPosition(1);
        }

        public boolean moveToNext() {
            return moveToPosition(pos + 1);
        }

        public boolean moveToPrevious() {
            return moveToPosition(pos - 1);
        }

        public boolean isFirst() {
            return pos == 0;
        }

        public boolean isLast() {
            return pos == 1;
        }

        public boolean isBeforeFirst() {
            return pos < 0;
        }

        public boolean isAfterLast() {
            return pos >= 2;
        }

        public boolean isClosed() {
            return closed;
        }

        public void close() {
            closed = true;
        }

        public int getColumnCount() {
            return 2;
        }

        public int getColumnIndex(String columnName) {
            if ("name".equals(columnName)) {
                return 0;
            }
            if ("n".equals(columnName)) {
                return 1;
            }
            return -1;
        }

        public int getColumnIndex(String columnName, int errorFormat) {
            return getColumnIndex(columnName);
        }

        public int getColumnIndexOrThrow(String columnName) {
            return getColumnIndex(columnName);
        }

        public String getColumnName(int columnIndex) {
            return columnIndex == 0 ? "name" : "n";
        }

        public String[] getColumnNames() {
            return new String[] {"name", "n"};
        }

        public String getString(int columnIndex) {
            return columnIndex == 0 ? "alpha" : "7";
        }

        public int getInt(int columnIndex) {
            return columnIndex == 1 ? 7 : 0;
        }

        public long getLong(int columnIndex) {
            return getInt(columnIndex);
        }

        public short getShort(int columnIndex) {
            return (short) getInt(columnIndex);
        }

        public double getDouble(int columnIndex) {
            return getInt(columnIndex);
        }

        public float getFloat(int columnIndex) {
            return getInt(columnIndex);
        }

        public byte[] getBlob(int columnIndex) {
            return null;
        }

        public int getType(int columnIndex) {
            return columnIndex == 1 ? FIELD_TYPE_INTEGER : FIELD_TYPE_STRING;
        }

        public boolean isNull(int columnIndex) {
            return false;
        }
    }

    public static void main(String[] args) {
        Bundle b = new Bundle();
        b.putString("s", "hello");
        b.putInt("i", 42);
        b.putLong("l", 9876543210L);
        b.putFloat("f", 1.5f);
        b.putDouble("d", 2.25);
        b.putBoolean("z", true);
        b.putByte("by", (byte) 7);
        b.putShort("sh", (short) 300);
        b.putChar("ch", 'Z');
        b.putStringArray("sa", new String[] {"a", "b"});
        b.putIntArray("ia", new int[] {1, 2, 3});
        b.putBooleanArray("ba", new boolean[] {true, false});
        ArrayList<String> sl = new ArrayList<String>();
        sl.add("x");
        sl.add("y");
        b.putStringArrayList("sl", sl);
        ArrayList<Integer> il = new ArrayList<Integer>();
        il.add(Integer.valueOf(5));
        il.add(Integer.valueOf(6));
        b.putIntegerArrayList("il", il);

        System.out.println(b.getString("s"));
        System.out.println(b.getInt("i"));
        System.out.println(b.getLong("l"));
        System.out.println((int) b.getFloat("f"));
        System.out.println((int) (b.getDouble("d") * 100));
        System.out.println(b.getBoolean("z"));
        System.out.println(b.getByte("by"));
        System.out.println(b.getShort("sh"));
        System.out.println(b.getChar("ch"));
        System.out.println(b.getString("missing") == null);
        System.out.println(b.getString("missing", "def"));
        System.out.println(b.getInt("missing", -1));
        System.out.println(b.getLong("missing", -2L));
        System.out.println(b.getBoolean("missing", true));

        String[] sa = b.getStringArray("sa");
        System.out.println(sa[0] + "," + sa[1]);
        int[] ia = b.getIntArray("ia");
        System.out.println(ia.length + ":" + ia[0] + ia[1] + ia[2]);
        boolean[] ba = b.getBooleanArray("ba");
        System.out.println(ba[0] + ":" + ba[1]);
        ArrayList<String> sl2 = b.getStringArrayList("sl");
        System.out.println(sl2.size() + ":" + sl2.get(0) + sl2.get(1));
        ArrayList<Integer> il2 = b.getIntegerArrayList("il");
        System.out.println(il2.size() + ":" + il2.get(1).intValue());
        System.out.println(b.getStringArrayList("nope") == null);
        System.out.println(b.getIntArray("nope") == null);

        Bundle child = new Bundle();
        child.putString("k", "v");
        b.putBundle("bundle", child);
        System.out.println(b.getBundle("bundle").getString("k"));
        System.out.println(b.getBundle("nope") == null);

        Item item = new Item("p1");
        b.putParcelable("parcel", item);
        Item got = b.getParcelable("parcel");
        System.out.println(got.name);

        Item[] items = new Item[] {new Item("q1"), new Item("q2")};
        b.putParcelableArray("parr", items);
        Parcelable[] parr = b.getParcelableArray("parr");
        System.out.println(parr.length + ":" + ((Item) parr[1]).name);

        ArrayList<Item> plist = new ArrayList<Item>();
        plist.add(new Item("r1"));
        plist.add(new Item("r2"));
        b.putParcelableArrayList("plist", plist);
        ArrayList<Item> plist2 = b.getParcelableArrayList("plist");
        System.out.println(plist2.size() + ":" + plist2.get(0).name);

        b.putSerializable("ser", new Tag("t1"));
        Tag tag = b.getSerializable("ser");
        System.out.println(tag.name);
        System.out.println(b.getParcelable("nope") == null);
        System.out.println(b.getParcelableArray("nope") == null);
        System.out.println(b.getParcelableArrayList("nope") == null);
        System.out.println(b.getSerializable("nope") == null);

        b.putCharSequence("cs", "seq");
        CharSequence cs = b.getCharSequence("cs");
        System.out.println(cs.toString());
        System.out.println(b.getCharSequence("nope", "fb").toString());
        System.out.println(b.getCharSequence("nope") == null);
        int before = b.size();
        b.remove("s");
        System.out.println(before > 0);
        System.out.println(b.containsKey("s"));
        System.out.println(b.keySet().size() + ":" + b.keySet().contains("i"));
        System.out.println(b.isEmpty());
        b.clear();
        System.out.println(b.size());

        SparseArray<String> sp = new SparseArray<String>();
        sp.put(5, "five");
        sp.put(2, "two");
        System.out.println(sp.size() + ":" + sp.get(2) + ":" + sp.keyAt(0) + ":" + sp.keyAt(1) + ":" + sp.valueAt(1));
        System.out.println(sp.get(9, "none") + ":" + sp.indexOfKey(5) + ":" + sp.indexOfKey(9));
        sp.remove(5);
        System.out.println(sp.size() + ":" + (sp.get(5) == null));
        sp.clear();
        System.out.println(sp.size());

        SparseIntArray si = new SparseIntArray();
        si.put(1, 10);
        si.put(3, 30);
        System.out.println(si.size() + ":" + si.get(3) + ":" + si.get(2, -7) + ":" + si.keyAt(0) + ":" + si.valueAt(1));
        si.delete(1);
        System.out.println(si.size() + ":" + si.indexOfKey(3));
        si.clear();
        System.out.println(si.size());

        SparseBooleanArray sb = new SparseBooleanArray();
        sb.put(4, true);
        System.out.println(sb.size() + ":" + sb.get(4) + ":" + sb.get(2, true) + ":" + sb.keyAt(0));
        sb.remove(4);
        System.out.println(sb.size());

        Paint paint = new Paint(Paint.ANTI_ALIAS_FLAG);
        paint.setColor(0xFF112233);
        paint.setTextSize(24.0f);
        paint.setAntiAlias(true);
        paint.setStyle(Paint.Style.STROKE);
        System.out.println(Color.red(paint.getColor()) + "," + Color.green(paint.getColor()) + "," + Color.blue(paint.getColor()));
        System.out.println((int) paint.getTextSize() + ":" + paint.isAntiAlias() + ":" + (paint.getStyle() == Paint.Style.STROKE));
        System.out.println((int) paint.measureText("abc"));
        System.out.println(paint.getStrokeWidth() == 0.0f);

        Bitmap bmp = Bitmap.createBitmap(100, 50, Bitmap.Config.ARGB_8888);
        Canvas canvas = new Canvas(bmp);
        canvas.drawColor(Color.BLACK);
        canvas.drawRect(0f, 0f, 10f, 10f, paint);
        canvas.drawRect(new RectF(0f, 0f, 5f, 5f), paint);
        canvas.drawLine(0f, 0f, 5f, 5f, paint);
        canvas.drawCircle(5f, 5f, 3f, paint);
        canvas.drawText("hi", 1f, 2f, paint);
        canvas.drawPath(new Path(), paint);
        int sc = canvas.save();
        canvas.translate(1f, 2f);
        canvas.restore();
        canvas.restoreToCount(sc);
        System.out.println(canvas.getWidth() + "x" + canvas.getHeight() + ":" + canvas.getBitmap().getWidth());

        RectF rf = new RectF(1.5f, 2.5f, 11.5f, 8.5f);
        System.out.println((int) rf.width() + "x" + (int) rf.height() + ":" + (int) rf.centerX() + ":" + rf.contains(5f, 5f) + ":" + rf.isEmpty());
        rf.offset(1f, 1f);
        System.out.println((int) rf.left + ":" + (int) rf.bottom);
        rf.setEmpty();
        System.out.println(rf.isEmpty());

        MotionEvent ev = MotionEvent.obtain(0L, 10L, MotionEvent.ACTION_DOWN, 5f, 7f, 0);
        System.out.println(ev.getAction() + ":" + ev.getActionMasked() + ":" + (int) ev.getX() + ":" + (int) ev.getY() + ":" + ev.getPointerCount());
        MotionEvent ev2 = MotionEvent.obtain(0L, 10L, MotionEvent.ACTION_POINTER_DOWN | (2 << MotionEvent.ACTION_POINTER_INDEX_SHIFT), 3f, 4f, 0);
        System.out.println(ev2.getActionIndex() + ":" + ev2.getActionMasked() + ":" + (int) ev2.getX(0));
        MotionEvent ev3 = MotionEvent.obtain(ev);
        System.out.println(ev3.getDownTime() + ":" + ev3.getEventTime() + ":" + (int) ev3.getRawY());
        ev.recycle();

        ValueAnimator va = ValueAnimator.ofInt(1, 10);
        va.setDuration(250L);
        va.setInterpolator(new LinearInterpolator());
        va.addUpdateListener(new Upd());
        va.start();
        System.out.println("va:" + ((Integer) va.getAnimatedValue()).intValue() + ":" + va.getDuration() + ":" + va.isStarted() + ":" + va.isRunning());
        va.cancel();
        System.out.println("va2:" + va.isStarted() + ":" + va.isRunning());
        ValueAnimator fa = ValueAnimator.ofFloat(1.5f, 4.5f);
        fa.start();
        System.out.println("fa:" + (int) ((Float) fa.getAnimatedValue()).floatValue());
        LinearInterpolator lin = new LinearInterpolator();
        System.out.println((int) (lin.getInterpolation(0.25f) * 100.0f));

        Uri uri = Uri.parse("https://example.com:8080/path/page?x=1&name=hello%20world#frag");
        System.out.println(uri.getScheme() + ":" + uri.getHost() + ":" + uri.getPort());
        System.out.println(uri.getPath() + ":" + uri.getLastPathSegment() + ":" + uri.getFragment());
        System.out.println(uri.getQueryParameter("x") + ":" + uri.getQueryParameter("name") + ":" + (uri.getQueryParameter("missing") == null));
        System.out.println(uri.getAuthority());
        System.out.println(uri.toString());
        Uri uri2 = Uri.parse("content://com.example.provider/items/42");
        System.out.println(uri2.getHost() + ":" + uri2.getPath() + ":" + uri2.getPort());

        FakeCursor cursor = new FakeCursor();
        System.out.println(cursor.getCount() + ":" + cursor.moveToFirst() + ":" + cursor.getString(0) + ":" + cursor.getInt(cursor.getColumnIndex("n")));
        System.out.println(cursor.moveToNext() + ":" + cursor.isLast() + ":" + cursor.moveToNext() + ":" + cursor.isAfterLast());
        System.out.println(cursor.getColumnCount() + ":" + cursor.getColumnName(1) + ":" + cursor.getColumnIndexOrThrow("name"));
        System.out.println(cursor.getType(1) == Cursor.FIELD_TYPE_INTEGER);
        cursor.close();
        System.out.println(cursor.isClosed());

        ContentValues cv = new ContentValues();
        cv.put("name", "widget");
        cv.put("count", Integer.valueOf(3));
        System.out.println(cv.getAsString("name") + ":" + cv.getAsInteger("count").intValue() + ":" + cv.size() + ":" + cv.containsKey("name"));
        cv.remove("name");
        System.out.println(cv.size() + ":" + (cv.getAsString("name") == null));
        ContentResolver cr = new ContentResolver(new Context());
        System.out.println((cr.query(null, null, null, null, null) == null) + ":" + (cr.insert(null, cv) == null) + ":" + cr.delete(null, null, null) + ":" + (cr.getType(null) == null));

        Activity activity = new Activity();
        InputMethodManager imm = (InputMethodManager) activity.getSystemService(Context.INPUT_METHOD_SERVICE);
        System.out.println(imm.showSoftInput(null, 0) + ":" + imm.hideSoftInputFromWindow(null, 0) + ":" + imm.isActive());

        Toolbar toolbar = new Toolbar(new Context());
        toolbar.setTitle("Main");
        toolbar.setSubtitle("Sub");
        toolbar.setTitleTextColor(0xFF00FF00);
        System.out.println(toolbar.getTitle() + ":" + toolbar.getSubtitle() + ":" + toolbar.getTitleTextColor());

        int spec = View.MeasureSpec.makeMeasureSpec(120, View.MeasureSpec.EXACTLY);
        System.out.println(View.MeasureSpec.getSize(spec) + ":" + (View.MeasureSpec.getMode(spec) == View.MeasureSpec.EXACTLY));
        ViewGroup.MarginLayoutParams mlp = new ViewGroup.MarginLayoutParams(10, 20);
        mlp.setMargins(3, 4, 5, 6);
        ViewGroup.LayoutParams lp = mlp;
        System.out.println(lp.width + "x" + lp.height + ":" + mlp.leftMargin + ":" + mlp.topMargin + ":" + mlp.rightMargin + ":" + mlp.bottomMargin);

        Pair<String, Integer> pair = Pair.create("a", Integer.valueOf(2));
        System.out.println(pair.first + ":" + pair.second.intValue());

        View view = new View(new Context());
        view.setPadding(1, 2, 3, 4);
        view.setLayoutParams(mlp);
        System.out.println(view.getPaddingLeft() + ":" + (view.getLayoutParams() == mlp));
    }
}
