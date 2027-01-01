package android.widget;

import android.content.Context;

public class ListView extends AdapterView {
    public ListView() {
        super();
    }

    public ListView(Context context) {
        super(context);
    }

    public void setDividerHeight(int height) {}

    public int getDividerHeight() {
        return 0;
    }

    public void setFooterDividersEnabled(boolean footerDividersEnabled) {}

    public void setHeaderDividersEnabled(boolean headerDividersEnabled) {}

    public void addHeaderView(android.view.View p0, java.lang.Object p1, boolean p2) {}
    public void dispatchDraw(android.graphics.Canvas p0) {}
    public android.widget.ListAdapter getAdapter() { return (android.widget.ListAdapter) super.getAdapter(); }
    public android.graphics.drawable.Drawable getDivider() { return null; }
    public boolean hasWindowFocus() { return false; }
    public boolean isInTouchMode() { return false; }
    public boolean onHoverEvent(android.view.MotionEvent p0) { return false; }
    public boolean onKeyDown(int p0, android.view.KeyEvent p1) { return false; }
    public void setAdapter(android.widget.ListAdapter p0) { super.setAdapter((android.widget.Adapter) p0); }
    public void setDivider(android.graphics.drawable.Drawable p0) {}
    public void setSelector(android.graphics.drawable.Drawable p0) {}
}
