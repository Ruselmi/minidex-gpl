package androidx.appcompat.app;

public class ActionBar {
    private CharSequence title;
    private CharSequence subtitle;
    private boolean showing = true;
    private boolean homeAsUp;
    private boolean showTitle = true;
    private boolean showHome = true;

    public ActionBar() {
    }

    public void setTitle(CharSequence title) {
        this.title = title == null ? null : title.toString();
    }

    public void setTitle(int resId) {
        this.title = "";
    }

    public CharSequence getTitle() {
        return title;
    }

    public void setSubtitle(CharSequence subtitle) {
        this.subtitle = subtitle == null ? null : subtitle.toString();
    }

    public void setSubtitle(int resId) {
        this.subtitle = "";
    }

    public CharSequence getSubtitle() {
        return subtitle;
    }

    public void setDisplayHomeAsUpEnabled(boolean showHomeAsUp) {
        this.homeAsUp = showHomeAsUp;
    }

    public boolean isHomeAsUpEnabled() {
        return homeAsUp;
    }

    public void setDisplayShowTitleEnabled(boolean showTitle) {
        this.showTitle = showTitle;
    }

    public boolean isShowing() {
        return showing;
    }

    public void show() {
        showing = true;
    }

    public void hide() {
        showing = false;
    }

    public void setDisplayShowHomeEnabled(boolean showHome) {
        this.showHome = showHome;
    }

    public int getHeight() {
        return 0;
    }
}
