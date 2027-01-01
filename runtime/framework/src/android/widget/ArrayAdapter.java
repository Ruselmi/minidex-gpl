package android.widget;

import android.content.Context;
import android.view.View;
import android.view.ViewGroup;

public class ArrayAdapter<T> extends BaseAdapter {
    private final Context context;
    private final int resource;
    private Object[] items;

    public ArrayAdapter(Context context, int resource) {
        this.context = context;
        this.resource = resource;
        this.items = new Object[0];
    }

    public ArrayAdapter(Context context, int resource, T[] objects) {
        this.context = context;
        this.resource = resource;
        if (objects == null) {
            this.items = new Object[0];
        } else {
            this.items = new Object[objects.length];
            for (int i = 0; i < objects.length; i++) {
                this.items[i] = objects[i];
            }
        }
    }

    public ArrayAdapter(Context context, int resource, java.util.List<T> objects) {
        this.context = context;
        this.resource = resource;
        this.items = toArray(objects);
    }

    private static Object[] toArray(java.util.List objects) {
        if (objects == null) {
            return new Object[0];
        }
        int size = objects.size();
        Object[] out = new Object[size];
        for (int i = 0; i < size; i++) {
            out[i] = objects.get(i);
        }
        return out;
    }

    public Context getContext() {
        return context;
    }

    @Override
    public int getCount() {
        return items.length;
    }

    @Override
    @SuppressWarnings("unchecked")
    public T getItem(int position) {
        if (position < 0 || position >= items.length) {
            return null;
        }
        return (T) items[position];
    }

    @Override
    public long getItemId(int position) {
        return position;
    }

    @Override
    public View getView(int position, View convertView, ViewGroup parent) {
        TextView view;
        if (convertView instanceof TextView) {
            view = (TextView) convertView;
        } else {
            view = new TextView(context);
        }
        Object item = position >= 0 && position < items.length ? items[position] : null;
        view.setText(item != null ? item.toString() : "");
        return view;
    }

    public void add(T object) {
        Object[] next = new Object[items.length + 1];
        for (int i = 0; i < items.length; i++) {
            next[i] = items[i];
        }
        next[items.length] = object;
        items = next;
    }

    public void insert(T object, int index) {
        if (index < 0 || index > items.length) {
            return;
        }
        Object[] next = new Object[items.length + 1];
        for (int i = 0; i < index; i++) {
            next[i] = items[i];
        }
        next[index] = object;
        for (int i = index; i < items.length; i++) {
            next[i + 1] = items[i];
        }
        items = next;
    }

    public void remove(T object) {
        int index = getPosition(object);
        if (index < 0) {
            return;
        }
        Object[] next = new Object[items.length - 1];
        for (int i = 0; i < index; i++) {
            next[i] = items[i];
        }
        for (int i = index + 1; i < items.length; i++) {
            next[i - 1] = items[i];
        }
        items = next;
    }

    public void clear() {
        items = new Object[0];
    }

    public int getPosition(T item) {
        for (int i = 0; i < items.length; i++) {
            if (item == null ? items[i] == null : item.equals(items[i])) {
                return i;
            }
        }
        return -1;
    }

    public void notifyDataSetChanged() {}

    public void setNotifyOnChange(boolean notifyOnChange) {}

    public void setDropDownViewResource(int p0) {}
}
