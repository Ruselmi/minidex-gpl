import android.content.Context;
import android.graphics.Bitmap;
import android.graphics.BitmapFactory;
import android.graphics.Canvas;
import android.graphics.Paint;
import android.graphics.Path;
import android.graphics.Rect;
import android.graphics.RectF;
import android.text.InputType;
import android.view.KeyEvent;
import android.view.MotionEvent;
import android.view.View;
import android.view.ViewGroup;
import android.view.inputmethod.EditorInfo;
import android.view.inputmethod.InputConnection;
import android.view.inputmethod.InputMethodManager;
import android.widget.EditText;
import android.widget.TextView;
import androidx.constraintlayout.widget.ConstraintLayout;
import androidx.constraintlayout.widget.ConstraintSet;
import androidx.recyclerview.widget.GridLayoutManager;
import androidx.recyclerview.widget.LinearLayoutManager;
import androidx.recyclerview.widget.RecyclerView;
import java.util.ArrayList;

public class UiFrameworkNext {
    static Context ctx = new Context();

    static class ItemAdapter extends RecyclerView.Adapter<ItemAdapter.VH> {
        final ArrayList<String> items;
        int creates;
        int binds;

        ItemAdapter(ArrayList<String> items) {
            this.items = items;
        }

        static class VH extends RecyclerView.ViewHolder {
            TextView tv;

            VH(TextView v) {
                super(v);
                tv = v;
            }
        }

        public VH onCreateViewHolder(ViewGroup parent, int viewType) {
            creates++;
            TextView tv = new TextView(ctx);
            tv.setLayoutParams(new RecyclerView.LayoutParams(
                    ViewGroup.LayoutParams.MATCH_PARENT, 40));
            return new VH(tv);
        }

        public void onBindViewHolder(VH holder, int position) {
            binds++;
            final int p = position;
            holder.tv.setText(items.get(position));
            holder.tv.setId(3000 + position);
            holder.tv.setOnClickListener(new View.OnClickListener() {
                public void onClick(View v) {
                    System.out.println("click " + p);
                }
            });
        }

        public int getItemCount() {
            return items.size();
        }
    }

    public static void main(String[] args) {
        ime();
        recycler();
        grid();
        constraints();
        graphics();
        bitmaps();
        System.out.println("done");
    }

    static void ime() {
        EditText et = new EditText(ctx);
        et.setInputType(InputType.TYPE_CLASS_TEXT | InputType.TYPE_TEXT_FLAG_CAP_WORDS);
        et.setImeOptions(EditorInfo.IME_ACTION_DONE);
        et.setHint("name");
        System.out.println(et.getInputType() + ":" + et.getImeOptions() + ":" + et.getHint());
        et.setText("hello");
        et.append(" world");
        System.out.println(et.getText() + ":" + et.getSelectionStart() + ":"
                + et.getSelectionEnd());
        et.selectAll();
        System.out.println(et.getSelectionStart() + ":" + et.getSelectionEnd());
        EditorInfo info = new EditorInfo();
        InputConnection ic = et.onCreateInputConnection(info);
        System.out.println(ic != null);
        System.out.println(info.inputType + ":" + info.imeOptions + ":" + info.actionId + ":"
                + info.hintText + ":" + info.initialSelStart + ":" + info.initialSelEnd);
        System.out.println(ic.commitText("replaced", 1));
        System.out.println(et.getText() + ":" + et.getSelectionStart());
        System.out.println(ic.getTextBeforeCursor(4, 0) + "|" + ic.getTextAfterCursor(4, 0));
        System.out.println(ic.setSelection(1, 3));
        System.out.println(ic.getSelectedText(0));
        ic.deleteSurroundingText(1, 2);
        System.out.println(et.getText() + ":" + et.getSelectionStart());
        et.setSelection(2);
        ic.commitText("+", 1);
        System.out.println(et.getText());
        System.out.println(ic.sendKeyEvent(new KeyEvent(KeyEvent.ACTION_DOWN, 67)));
        System.out.println(et.getText());
        final int[] action = new int[] { -1 };
        et.setOnEditorActionListener(new TextView.OnEditorActionListener() {
            public boolean onEditorAction(TextView v, int actionId, KeyEvent event) {
                action[0] = actionId;
                return true;
            }
        });
        System.out.println(ic.performEditorAction(EditorInfo.IME_ACTION_DONE));
        System.out.println(action[0]);
        InputMethodManager imm = (InputMethodManager) ctx
                .getSystemService(Context.INPUT_METHOD_SERVICE);
        System.out.println(imm.showSoftInput(et, 0) + ":" + imm.isActive() + ":"
                + imm.isSoftInputShown());
        System.out.println(imm.hideSoftInputFromWindow(null, 0) + ":" + imm.isActive());
    }

    static void recycler() {
        ArrayList<String> data = new ArrayList<String>();
        data.add("a");
        data.add("b");
        data.add("c");
        data.add("d");
        data.add("e");
        ItemAdapter adapter = new ItemAdapter(data);
        RecyclerView rv = new RecyclerView(ctx);
        LinearLayoutManager lm = new LinearLayoutManager(ctx);
        rv.setLayoutManager(lm);
        rv.setAdapter(adapter);
        final int[] scrolled = new int[] { 0, 0, 0 };
        rv.addOnScrollListener(new RecyclerView.OnScrollListener() {
            public void onScrolled(RecyclerView r, int dx, int dy) {
                scrolled[0] += dx;
                scrolled[1] += dy;
                scrolled[2]++;
            }
        });
        int wSpec = View.MeasureSpec.makeMeasureSpec(200, View.MeasureSpec.EXACTLY);
        int hSpec = View.MeasureSpec.makeMeasureSpec(120, View.MeasureSpec.EXACTLY);
        rv.measure(wSpec, hSpec);
        rv.layout(0, 0, 200, 120);
        System.out.println(rv.getChildCount());
        System.out.println(rv.getMeasuredWidth() + "x" + rv.getMeasuredHeight());
        System.out.println(adapter.creates + ":" + adapter.binds);
        System.out.println(rv.getChildAdapterPosition(rv.getChildAt(1)));
        RecyclerView.ViewHolder vh1 = rv.findViewHolderForAdapterPosition(1);
        System.out.println(vh1 != null);
        System.out.println(((TextView) vh1.itemView).getText());
        System.out.println(lm.findFirstVisibleItemPosition() + ":"
                + lm.findLastVisibleItemPosition());
        System.out.println(rv.getChildAt(0).getTop() + ":" + rv.getChildAt(1).getTop() + ":"
                + rv.getChildAt(1).getBottom());
        MotionEvent down = MotionEvent.obtain(0, 0, MotionEvent.ACTION_DOWN, 15f, 50f, 0);
        MotionEvent up = MotionEvent.obtain(0, 0, MotionEvent.ACTION_UP, 15f, 50f, 0);
        System.out.println(rv.dispatchTouchEvent(down) + ":" + rv.dispatchTouchEvent(up));
        data.add("f");
        adapter.notifyItemInserted(5);
        System.out.println(rv.getAdapter().getItemCount() + ":" + rv.getChildCount());
        data.remove(0);
        adapter.notifyItemRemoved(0);
        System.out.println(rv.getChildCount() + ":"
                + ((TextView) rv.findViewHolderForAdapterPosition(0).itemView).getText());
        data.set(1, "BB");
        adapter.notifyItemChanged(1);
        System.out.println(((TextView) rv.findViewHolderForAdapterPosition(1).itemView).getText());
        rv.scrollToPosition(3);
        System.out.println(lm.findFirstVisibleItemPosition() + ":" + rv.getChildCount());
        rv.smoothScrollToPosition(0);
        System.out.println(lm.findFirstVisibleItemPosition() + ":" + scrolled[2]);
        ItemAdapter adapter2 = new ItemAdapter(new ArrayList<String>());
        adapter2.items.add("x");
        rv.swapAdapter(adapter2, true);
        System.out.println((rv.getAdapter() == adapter2) + ":" + rv.getChildCount());
        System.out.println(rv.getItemDecorationCount());
        rv.setItemAnimator(new androidx.recyclerview.widget.DefaultItemAnimator());
        System.out.println(rv.getItemAnimator().isRunning());
    }

    static void grid() {
        ArrayList<String> gdata = new ArrayList<String>();
        gdata.add("g0");
        gdata.add("g1");
        gdata.add("g2");
        gdata.add("g3");
        GridLayoutManager glm = new GridLayoutManager(ctx, 2);
        RecyclerView rg = new RecyclerView(ctx);
        rg.setLayoutManager(glm);
        rg.setAdapter(new ItemAdapter(gdata));
        rg.measure(View.MeasureSpec.makeMeasureSpec(200, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(120, View.MeasureSpec.EXACTLY));
        rg.layout(0, 0, 200, 120);
        System.out.println(rg.getChildCount());
        View c0 = rg.getChildAt(0);
        View c1 = rg.getChildAt(1);
        View c2 = rg.getChildAt(2);
        System.out.println(c0.getLeft() + "," + c0.getTop() + "," + c0.getRight() + ","
                + c0.getBottom());
        System.out.println(c1.getLeft() + "," + c1.getTop() + "," + c1.getRight() + ","
                + c1.getBottom());
        System.out.println(c2.getLeft() + "," + c2.getTop() + "," + c2.getRight() + ","
                + c2.getBottom());
        System.out.println(glm.getSpanCount() + ":"
                + rg.getChildViewHolder(c2).getAdapterPosition());
    }

    static void constraints() {
        ConstraintLayout cl = new ConstraintLayout(ctx);
        TextView title = new TextView(ctx);
        title.setId(101);
        ConstraintLayout.LayoutParams tlp = new ConstraintLayout.LayoutParams(100, 30);
        tlp.leftToLeft = 0;
        tlp.rightToRight = 0;
        tlp.topToTop = 0;
        tlp.horizontalBias = 0.25f;
        title.setLayoutParams(tlp);
        cl.addView(title);

        TextView body = new TextView(ctx);
        body.setId(102);
        ConstraintLayout.LayoutParams blp = new ConstraintLayout.LayoutParams(0, 20);
        blp.leftToLeft = 101;
        blp.rightToRight = 101;
        blp.topToBottom = 101;
        blp.topMargin = 5;
        blp.horizontalBias = 0.0f;
        body.setLayoutParams(blp);
        cl.addView(body);

        TextView corner = new TextView(ctx);
        corner.setId(103);
        ConstraintLayout.LayoutParams clp = new ConstraintLayout.LayoutParams(40, 20);
        clp.rightToRight = 0;
        clp.bottomToBottom = 0;
        corner.setLayoutParams(clp);
        cl.addView(corner);

        cl.measure(View.MeasureSpec.makeMeasureSpec(300, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(200, View.MeasureSpec.EXACTLY));
        cl.layout(0, 0, 300, 200);
        System.out.println(title.getLeft() + "," + title.getTop() + "," + title.getRight() + ","
                + title.getBottom());
        System.out.println(body.getLeft() + "," + body.getTop() + "," + body.getRight() + ","
                + body.getBottom());
        System.out.println(corner.getLeft() + "," + corner.getTop() + "," + corner.getRight()
                + "," + corner.getBottom());

        ConstraintSet cs = new ConstraintSet();
        cs.connect(101, ConstraintSet.LEFT, ConstraintSet.PARENT_ID, ConstraintSet.LEFT, 10);
        cs.connect(101, ConstraintSet.RIGHT, ConstraintSet.PARENT_ID, ConstraintSet.RIGHT, 0);
        cs.setHorizontalBias(101, 0.5f);
        cs.setWidth(101, 80);
        cs.setHeight(101, 30);
        cs.setMargin(101, ConstraintSet.TOP, 20);
        cs.applyTo(cl);
        cl.measure(View.MeasureSpec.makeMeasureSpec(300, View.MeasureSpec.EXACTLY),
                View.MeasureSpec.makeMeasureSpec(200, View.MeasureSpec.EXACTLY));
        cl.layout(0, 0, 300, 200);
        System.out.println(title.getLeft() + "," + title.getTop() + "," + title.getRight() + ","
                + title.getBottom());
    }

    static void graphics() {
        Bitmap bmp = Bitmap.createBitmap(32, 32);
        Canvas canvas = new Canvas(bmp);
        Paint p = new Paint();
        p.setColor(0xFFFF0000);
        p.setStyle(Paint.Style.FILL);
        Path path = new Path();
        path.moveTo(2, 2);
        path.lineTo(10, 2);
        path.lineTo(10, 10);
        path.lineTo(2, 10);
        path.close();
        System.out.println(path.isEmpty() + ":" + path.isRect(new RectF()));
        canvas.drawPath(path, p);
        System.out.println(bmp.getPixel(5, 5) + ":" + bmp.getPixel(20, 20));
        RectF bounds = new RectF();
        path.computeBounds(bounds, true);
        System.out.println(bounds.left + "," + bounds.top + "," + bounds.right + ","
                + bounds.bottom);
        p.setStyle(Paint.Style.STROKE);
        p.setColor(0xFF00FF00);
        p.setStrokeWidth(2);
        canvas.drawLine(1, 20, 20, 20, p);
        System.out.println(bmp.getPixel(10, 20) + ":" + bmp.getPixel(10, 10));
        canvas.save();
        canvas.clipRect(0, 0, 16, 16);
        System.out.println(canvas.getClipBounds(new Rect()));
        p.setColor(0xFF0000FF);
        p.setStyle(Paint.Style.FILL);
        canvas.drawRect(0, 0, 32, 32, p);
        canvas.restore();
        System.out.println(bmp.getPixel(5, 12) + ":" + bmp.getPixel(20, 12));
        Bitmap src = Bitmap.createBitmap(2, 2);
        src.setPixel(0, 0, 0xFFFFFFFF);
        src.setPixel(1, 0, 0xFF00FFFF);
        src.setPixel(0, 1, 0xFFFF00FF);
        src.setPixel(1, 1, 0xFF000000);
        Bitmap dst = Bitmap.createBitmap(8, 8);
        Canvas dc = new Canvas(dst);
        dc.drawBitmap(src, null, new Rect(0, 0, 8, 8), null);
        System.out.println(dst.getPixel(1, 1) + ":" + dst.getPixel(6, 1) + ":"
                + dst.getPixel(1, 6) + ":" + dst.getPixel(6, 6));
    }

    static void bitmaps() {
        byte[] png = new byte[] { -119, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 2, 0, 0, 0, 2, 8, 6, 0, 0, 0, 114, -74, 13, 36, 0, 0, 0, 18, 73, 68, 65, 84, 120, -100, 99, -8, -49, -64, -16, 31, 12, -127, 52, 24, 0, 0, 73, -56, 9, -9, -7, -85, -74, 13, 0, 0, 0, 0, 73, 69, 78, 68, -82, 66, 96, -126 };
        byte[] bmp = new byte[] { 66, 77, 70, 0, 0, 0, 0, 0, 0, 0, 54, 0, 0, 0, 40, 0, 0, 0, 2, 0,
                0, 0, 2, 0, 0, 0, 1, 0, 24, 0, 0, 0, 0, 0, 16, 0, 0, 0, 19, 11, 0, 0, 19, 11, 0,
                0, 0, 0, 0, 0, 0, 0, 0, 0, -1, 0, 0, -1, -1, -1, 0, 0, 0, 0, -1, 0, -1, 0, 0, 0 };
        BitmapFactory.Options opts = new BitmapFactory.Options();
        opts.inJustDecodeBounds = true;
        System.out.println(BitmapFactory.decodeByteArray(png, 0, png.length, opts) == null);
        System.out.println(opts.outWidth + "x" + opts.outHeight + ":" + opts.outMimeType);
        Bitmap p1 = BitmapFactory.decodeByteArray(png, 0, png.length);
        System.out.println(p1.getWidth() + "x" + p1.getHeight() + ":"
                + Integer.toHexString(p1.getPixel(0, 0)) + ":"
                + Integer.toHexString(p1.getPixel(1, 0)) + ":"
                + Integer.toHexString(p1.getPixel(0, 1)) + ":"
                + Integer.toHexString(p1.getPixel(1, 1)));
        Bitmap p2 = BitmapFactory.decodeByteArray(bmp, 0, bmp.length);
        System.out.println(p2.getWidth() + "x" + p2.getHeight() + ":"
                + Integer.toHexString(p2.getPixel(0, 0)) + ":"
                + Integer.toHexString(p2.getPixel(1, 0)) + ":"
                + Integer.toHexString(p2.getPixel(0, 1)) + ":"
                + Integer.toHexString(p2.getPixel(1, 1)));
        BitmapFactory.Options sample = new BitmapFactory.Options();
        sample.inSampleSize = 2;
        Bitmap p3 = BitmapFactory.decodeByteArray(png, 0, png.length, sample);
        System.out.println(p3.getWidth() + "x" + p3.getHeight() + ":"
                + Integer.toHexString(p3.getPixel(0, 0)));
        Bitmap p4 = BitmapFactory.decodeStream(new java.io.ByteArrayInputStream(png));
        System.out.println((p4 != null) + ":" + p4.getWidth());
        System.out.println(BitmapFactory.decodeByteArray(new byte[] { 1, 2, 3, 4 }, 0, 4) == null);
    }
}
