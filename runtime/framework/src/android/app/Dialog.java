package android.app;

import android.content.Context;
import android.content.DialogInterface;
import android.view.View;
import android.view.Window;

public class Dialog implements DialogInterface {
    private final Context context;
    private final Window window;
    private boolean showing;
    private boolean cancelable = true;
    private boolean canceledOnTouchOutside = true;
    private View contentView;

    public Dialog(Context context) {
        this.context = context;
        this.window = new Window(context);
    }

    public Dialog(Context context, int themeResId) {
        this(context);
    }

    public Context getContext() {
        return context;
    }

    public Window getWindow() {
        return window;
    }

    public void show() {
        showing = true;
    }

    public void dismiss() {
        showing = false;
    }

    public void cancel() {
        showing = false;
    }

    public boolean isShowing() {
        return showing;
    }

    public void setTitle(CharSequence title) {
        window.setTitle(title);
    }

    public void setTitle(int titleId) {
        window.setTitle(titleId);
    }

    public CharSequence getTitle() {
        return window.getTitle();
    }

    public void setContentView(View view) {
        this.contentView = view;
        window.setContentView(view);
    }

    public void setContentView(int layoutResID) {
        window.setContentView(layoutResID);
    }

    public View findViewById(int id) {
        if (contentView == null) {
            return null;
        }
        return contentView.findViewById(id);
    }

    public void setCancelable(boolean flag) {
        this.cancelable = flag;
    }

    public void setCanceledOnTouchOutside(boolean cancel) {
        this.canceledOnTouchOutside = cancel;
    }

    public boolean isCancelable() {
        return cancelable;
    }

    public boolean isCanceledOnTouchOutside() {
        return canceledOnTouchOutside;
    }

    public void hide() {
        showing = false;
    }

    public void addContentView(android.view.View p0, android.view.ViewGroup.LayoutParams p1) {}
    public boolean dispatchKeyEvent(android.view.KeyEvent p0) { return false; }
    public android.view.LayoutInflater getLayoutInflater() { return null; }
    public android.window.OnBackInvokedDispatcher getOnBackInvokedDispatcher() { return null; }
    public void onAttachedToWindow() {}
    public void onBackPressed() {}
    public void onCreate(android.os.Bundle p0) {}
    public boolean onKeyDown(int p0, android.view.KeyEvent p1) { return false; }
    public boolean onKeyUp(int p0, android.view.KeyEvent p1) { return false; }
    public void onRestoreInstanceState(android.os.Bundle p0) {}
    public android.os.Bundle onSaveInstanceState() { return null; }
    public void onStart() {}
    public void onStop() {}
    public boolean onTouchEvent(android.view.MotionEvent p0) { return false; }
    public boolean requestWindowFeature(int p0) { return false; }
    public void setContentView(android.view.View p0, android.view.ViewGroup.LayoutParams p1) {}
    public void setOnCancelListener(android.content.DialogInterface.OnCancelListener p0) {}
    public void setOnDismissListener(android.content.DialogInterface.OnDismissListener p0) {}
    public void setOnKeyListener(android.content.DialogInterface.OnKeyListener p0) {}
    public void setOwnerActivity(android.app.Activity p0) {}
}
