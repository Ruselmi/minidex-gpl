package android.view;

public interface Menu {
    int NONE = 0;
    int FIRST = 1;
    int CATEGORY_CONTAINER = 0x00010000;
    int CATEGORY_SYSTEM = 0x00020000;
    int CATEGORY_SECONDARY = 0x00030000;
    int CATEGORY_ALTERNATIVE = 0x00040000;
    int USER_MASK = 0x0000ffff;

    MenuItem add(CharSequence title);

    MenuItem add(int titleRes);

    MenuItem add(int groupId, int itemId, int order, CharSequence title);

    MenuItem add(int groupId, int itemId, int order, int titleRes);

    MenuItem findItem(int id);

    int size();

    void removeItem(int id);

    void removeGroup(int groupId);

    void clear();

    void setGroupVisible(int group, boolean visible);

    MenuItem getItem(int index);

    default android.view.SubMenu addSubMenu(int p0, int p1, int p2, java.lang.CharSequence p3) { return null; }
    default boolean performShortcut(int p0, android.view.KeyEvent p1, int p2) { return false; }
    default void setQwertyMode(boolean p0) {}
}
