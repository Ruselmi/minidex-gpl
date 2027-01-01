package android.widget;

import android.view.View;
import android.view.ViewGroup;

public abstract class BaseAdapter implements ListAdapter {
    public BaseAdapter() {}

    @Override
    public abstract int getCount();

    @Override
    public Object getItem(int position) {
        return null;
    }

    @Override
    public long getItemId(int position) {
        return 0L;
    }

    @Override
    public abstract View getView(int position, View convertView, ViewGroup parent);

    @Override
    public int getItemViewType(int position) {
        return 0;
    }

    @Override
    public int getViewTypeCount() {
        return 1;
    }

    @Override
    public boolean hasStableIds() {
        return false;
    }

    @Override
    public boolean isEmpty() {
        return getCount() == 0;
    }

    public void notifyDataSetChanged() {}
    public void notifyDataSetInvalidated() {}
}
