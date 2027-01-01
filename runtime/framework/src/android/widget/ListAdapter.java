package android.widget;

public interface ListAdapter extends Adapter {

    default boolean areAllItemsEnabled() { return false; }
    default boolean isEnabled(int p0) { return false; }
}
