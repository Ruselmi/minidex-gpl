package android.widget;

public interface ListAdapter extends SpinnerAdapter {

    default boolean areAllItemsEnabled() { return false; }
    default boolean isEnabled(int p0) { return false; }
}
