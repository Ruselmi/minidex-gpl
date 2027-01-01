package android.widget;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;

public class AdapterView extends ViewGroup {
    public interface OnItemClickListener {
        void onItemClick(AdapterView parent, View view, int position, long id);
    }

    public interface OnItemLongClickListener {
        boolean onItemLongClick(AdapterView parent, View view, int position, long id);
    }

    public interface OnItemSelectedListener {
        void onItemSelected(AdapterView parent, View view, int position, long id);
        void onNothingSelected(AdapterView parent);
    }

    private int selectedPosition = -1;
    private Adapter adapter;
    private OnItemClickListener itemClickListener;
    private OnItemLongClickListener itemLongClickListener;
    private OnItemSelectedListener itemSelectedListener;

    public AdapterView() {}

    public AdapterView(Context context) {
        super(context);
    }

    public void setOnItemClickListener(OnItemClickListener listener) {
        this.itemClickListener = listener;
    }

    public OnItemClickListener getOnItemClickListener() {
        return itemClickListener;
    }

    public void setOnItemLongClickListener(OnItemLongClickListener listener) {
        this.itemLongClickListener = listener;
    }

    public OnItemLongClickListener getOnItemLongClickListener() {
        return itemLongClickListener;
    }

    public void setOnItemSelectedListener(OnItemSelectedListener listener) {
        this.itemSelectedListener = listener;
    }

    public OnItemSelectedListener getOnItemSelectedListener() {
        return itemSelectedListener;
    }

    public int getSelectedItemPosition() {
        return selectedPosition;
    }

    public void setSelection(int position) {
        this.selectedPosition = position;
    }

    public Object getSelectedItem() {
        return null;
    }

    public long getSelectedItemId() {
        return -1L;
    }

    public int getCount() {
        return adapter != null ? adapter.getCount() : getChildCount();
    }

    public void setAdapter(Object adapter) {}

    public void setAdapter(Adapter adapter) {
        this.adapter = adapter;
    }

    public Adapter getAdapter() {
        return adapter;
    }

    public boolean performItemClick(View view, int position, long id) {
        if (itemClickListener != null) {
            itemClickListener.onItemClick(this, view, position, id);
            return true;
        }
        return false;
    }

    public boolean performLongClick(View view, int position, long id) {
        if (itemLongClickListener != null) {
            return itemLongClickListener.onItemLongClick(this, view, position, id);
        }
        return false;
    }

    public int getFirstVisiblePosition() { return 0; }
    public long getItemIdAtPosition(int p0) { return 0L; }
    public int getLastVisiblePosition() { return 0; }
    public int getPositionForView(android.view.View p0) { return 0; }
    public android.view.View getSelectedView() { return null; }
}
