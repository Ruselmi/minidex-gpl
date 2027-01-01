package android.view;

public class ActionProvider {
    public boolean hasSubMenu() { return false; }
    public boolean isVisible() { return false; }
    public android.view.View onCreateActionView(android.view.MenuItem p0) { return null; }
    public boolean onPerformDefaultAction() { return false; }
    public void onPrepareSubMenu(android.view.SubMenu p0) {}
    public boolean overridesItemVisibility() { return false; }
    public void setVisibilityListener(android.view.ActionProvider.VisibilityListener p0) {}
    public static class VisibilityListener {
    }
}
