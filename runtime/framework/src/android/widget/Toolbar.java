package android.widget;

import android.content.Context;
import android.graphics.drawable.Drawable;
import android.view.ViewGroup;

public class Toolbar extends ViewGroup {
    private CharSequence title;
    private CharSequence subtitle;
    private int titleTextColor;
    private int subtitleTextColor;
    private Drawable navigationIcon;
    private Drawable logo;

    public Toolbar(Context context) {
        super(context);
    }

    public void setTitle(CharSequence title) {
        this.title = title;
    }

    public void setTitle(int resId) {
        this.title = "";
    }

    public CharSequence getTitle() {
        return title;
    }

    public void setSubtitle(CharSequence subtitle) {
        this.subtitle = subtitle;
    }

    public void setSubtitle(int resId) {
        this.subtitle = "";
    }

    public CharSequence getSubtitle() {
        return subtitle;
    }

    public void setTitleTextColor(int color) {
        this.titleTextColor = color;
    }

    public int getTitleTextColor() {
        return titleTextColor;
    }

    public void setSubtitleTextColor(int color) {
        this.subtitleTextColor = color;
    }

    public int getSubtitleTextColor() {
        return subtitleTextColor;
    }

    public void setNavigationIcon(int resId) {}

    public void setNavigationIcon(Drawable icon) {
        this.navigationIcon = icon;
    }

    public Drawable getNavigationIcon() {
        return navigationIcon;
    }

    public void setLogo(int resId) {}

    public void setLogo(Drawable logo) {
        this.logo = logo;
    }

    public Drawable getLogo() {
        return logo;
    }

    public void setContentInsetsRelative(int contentInsetStart, int contentInsetEnd) {}

    public void setContentInsetsAbsolute(int contentInsetLeft, int contentInsetRight) {}

    public void setPadding(int left, int top, int right, int bottom) {}

    public boolean showOverflowMenu() {
        return false;
    }

    public boolean hideOverflowMenu() {
        return false;
    }

    public boolean isOverflowMenuShowing() {
        return false;
    }

    public void setOnMenuItemClickListener(Object listener) {}

    public Menu getMenu() {
        return new Menu();
    }

    public static class Menu {
        public Menu() {}
    }
}
