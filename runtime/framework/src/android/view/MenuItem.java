package android.view;

public interface MenuItem {
    int SHOW_AS_ACTION_NEVER = 0;
    int SHOW_AS_ACTION_IF_ROOM = 1;
    int SHOW_AS_ACTION_ALWAYS = 2;

    interface OnMenuItemClickListener {
        boolean onMenuItemClick(MenuItem item);
    }

    MenuItem setIcon(int iconRes);

    MenuItem setIcon(android.graphics.drawable.Drawable icon);

    MenuItem setTitle(int title);

    MenuItem setTitle(CharSequence title);

    MenuItem setTitleCondensed(CharSequence title);

    MenuItem setVisible(boolean visible);

    MenuItem setEnabled(boolean enabled);

    boolean isEnabled();

    MenuItem setCheckable(boolean checkable);

    MenuItem setChecked(boolean checked);

    boolean isChecked();

    MenuItem setOnMenuItemClickListener(OnMenuItemClickListener menuItemClickListener);

    MenuItem setShowAsAction(int actionEnum);

    MenuItem setShowAsActionFlags(int actionEnum);

    MenuItem setActionView(int resId);

    MenuItem setActionView(View view);

    Menu getSubMenu();

    int getItemId();

    CharSequence getTitle();

    CharSequence getTitleCondensed();

    MenuItem setOnActionExpandListener(OnActionExpandListener listener);

    interface OnActionExpandListener {
        boolean onMenuItemActionExpand(MenuItem item);

        boolean onMenuItemActionCollapse(MenuItem item);
    }

    default boolean collapseActionView() { return false; }
    default boolean expandActionView() { return false; }
    default android.view.View getActionView() { return null; }
    default int getAlphabeticModifiers() { return 0; }
    default char getAlphabeticShortcut() { return 0; }
    default java.lang.CharSequence getContentDescription() { return null; }
    default int getGroupId() { return 0; }
    default android.graphics.drawable.Drawable getIcon() { return null; }
    default android.content.res.ColorStateList getIconTintList() { return null; }
    default android.graphics.PorterDuff.Mode getIconTintMode() { return null; }
    default android.content.Intent getIntent() { return null; }
    default android.view.ContextMenu.ContextMenuInfo getMenuInfo() { return null; }
    default int getNumericModifiers() { return 0; }
    default char getNumericShortcut() { return 0; }
    default int getOrder() { return 0; }
    default java.lang.CharSequence getTooltipText() { return null; }
    default boolean hasSubMenu() { return false; }
    default boolean isActionViewExpanded() { return false; }
    default boolean isCheckable() { return false; }
    default boolean isVisible() { return false; }
    default android.view.MenuItem setAlphabeticShortcut(char p0) { return null; }
    default android.view.MenuItem setAlphabeticShortcut(char p0, int p1) { return null; }
    default android.view.MenuItem setContentDescription(java.lang.CharSequence p0) { return null; }
    default android.view.MenuItem setIconTintList(android.content.res.ColorStateList p0) { return null; }
    default android.view.MenuItem setIconTintMode(android.graphics.PorterDuff.Mode p0) { return null; }
    default android.view.MenuItem setIntent(android.content.Intent p0) { return null; }
    default android.view.MenuItem setNumericShortcut(char p0) { return null; }
    default android.view.MenuItem setNumericShortcut(char p0, int p1) { return null; }
    default android.view.MenuItem setShortcut(char p0, char p1) { return null; }
    default android.view.MenuItem setShortcut(char p0, char p1, int p2, int p3) { return null; }
    default android.view.MenuItem setTooltipText(java.lang.CharSequence p0) { return null; }
}
