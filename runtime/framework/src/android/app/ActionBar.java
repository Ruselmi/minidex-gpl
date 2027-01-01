package android.app;

public class ActionBar {
    private String title;
    private boolean showing = true;

    public ActionBar() {}

    public void setTitle(CharSequence title) {
        this.title = title != null ? title.toString() : null;
    }

    public void setTitle(int resId) {
        this.title = "";
    }

    public CharSequence getTitle() {
        return title;
    }

    public void hide() {
        showing = false;
    }

    public void show() {
        showing = true;
    }

    public boolean isShowing() {
        return showing;
    }
}
