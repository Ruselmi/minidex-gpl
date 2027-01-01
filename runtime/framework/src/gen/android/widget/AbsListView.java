package android.widget;

public class AbsListView {
    public boolean canScrollList(int p0) { return false; }
    public int getChoiceMode() { return 0; }
    public int getListPaddingBottom() { return 0; }
    public int getListPaddingTop() { return 0; }
    public android.graphics.drawable.Drawable getSelector() { return null; }
    public boolean isItemChecked(int p0) { return false; }
    public boolean isSelectedChildViewEnabled() { return false; }
    public void layoutChildren() {}
    public int pointToPosition(int p0, int p1) { return 0; }
    public void scrollListBy(int p0) {}
    public void setAdapter(android.widget.ListAdapter p0) {}
    public void setCacheColorHint(int p0) {}
    public void setChoiceMode(int p0) {}
    public void setItemChecked(int p0, boolean p1) {}
    public void setOnScrollListener(android.widget.AbsListView.OnScrollListener p0) {}
    public void setSelectedChildViewEnabled(boolean p0) {}
    public void setSelectionFromTop(int p0, int p1) {}
    public static class OnScrollListener {
    }
    public static class SelectionBoundsAdjuster {
    }
}
