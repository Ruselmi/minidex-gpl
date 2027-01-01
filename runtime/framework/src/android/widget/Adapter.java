package android.widget;

import android.view.View;
import android.view.ViewGroup;

public interface Adapter {
    int getCount();

    Object getItem(int position);

    long getItemId(int position);

    View getView(int position, View convertView, ViewGroup parent);

    int getItemViewType(int position);

    int getViewTypeCount();

    boolean hasStableIds();

    boolean isEmpty();

    default void registerDataSetObserver(android.database.DataSetObserver p0) {}
    default void unregisterDataSetObserver(android.database.DataSetObserver p0) {}
}
