package android.content;

import android.content.res.Resources;

public class ContextWrapper extends Context {
    protected Context base;

    public ContextWrapper(Context base) {
        this.base = base;
    }

    protected void attachBaseContext(Context base) {
        this.base = base;
    }

    public Context getBaseContext() {
        return base;
    }

    @Override
    public Context getApplicationContext() {
        return base != null ? base.getApplicationContext() : this;
    }

    @Override
    public String getPackageName() {
        return base != null ? base.getPackageName() : super.getPackageName();
    }

    @Override
    public Resources getResources() {
        return base != null ? base.getResources() : super.getResources();
    }

    @Override
    public Object getSystemService(String name) {
        return base != null ? base.getSystemService(name) : super.getSystemService(name);
    }

    @Override
    public String getString(int resId) {
        return base != null ? base.getString(resId) : super.getString(resId);
    }

    @Override
    public CharSequence getText(int resId) {
        return base != null ? base.getText(resId) : super.getText(resId);
    }

    @Override
    public ContentResolver getContentResolver() {
        return base != null ? base.getContentResolver() : super.getContentResolver();
    }

    @Override
    public SharedPreferences getSharedPreferences(String name, int mode) {
        return base != null ? base.getSharedPreferences(name, mode) : super.getSharedPreferences(name, mode);
    }

    public boolean isRestricted() {
        return false;
    }
}
