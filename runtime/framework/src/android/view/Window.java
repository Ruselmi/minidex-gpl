package android.view;

import android.content.Context;

public class Window {
    public static final int FEATURE_OPTIONS_PANEL = 0;
    public static final int FEATURE_NO_TITLE = 1;
    public static final int FEATURE_PROGRESS = 2;
    public static final int FEATURE_LEFT_ICON = 3;
    public static final int FEATURE_RIGHT_ICON = 4;
    public static final int FEATURE_INDETERMINATE_PROGRESS = 5;
    public static final int FEATURE_CONTEXT_MENU = 6;
    public static final int FEATURE_CUSTOM_TITLE = 7;
    public static final int FEATURE_ACTION_BAR = 8;
    public static final int FEATURE_ACTION_BAR_OVERLAY = 9;

    public interface Callback {
        boolean dispatchKeyEvent(KeyEvent event);

        boolean dispatchKeyShortcutEvent(KeyEvent event);

        boolean dispatchTouchEvent(MotionEvent event);

        boolean dispatchTrackballEvent(MotionEvent event);

        boolean dispatchGenericMotionEvent(MotionEvent event);

        boolean dispatchPopulateAccessibilityEvent(android.view.accessibility.AccessibilityEvent event);

        View onCreatePanelView(int featureId);

        boolean onCreatePanelMenu(int featureId, Menu menu);

        boolean onPreparePanel(int featureId, View view, Menu menu);

        boolean onMenuOpened(int featureId, Menu menu);

        boolean onMenuItemSelected(int featureId, MenuItem item);

        void onWindowAttributesChanged(WindowManager.LayoutParams attrs);

        void onContentChanged();

        void onWindowFocusChanged(boolean hasFocus);

        void onAttachedToWindow();

        void onDetachedFromWindow();

        void onPanelClosed(int featureId, Menu menu);

        boolean onSearchRequested();

        boolean onSearchRequested(android.view.SearchEvent searchEvent);

        ActionMode onWindowStartingActionMode(ActionMode.Callback callback);

        ActionMode onWindowStartingActionMode(ActionMode.Callback callback, int type);

        void onActionModeStarted(ActionMode mode);

        void onActionModeFinished(ActionMode mode);

        boolean onPointerCaptureChanged(boolean hasCapture);

        void onProvideKeyboardShortcuts(java.util.List<android.view.KeyboardShortcutGroup> data, Menu menu, int deviceId);
    
}

    private final Context context;
    private String title;
    private View decorView;
    private ViewGroup decorContent;
    private View contentView;
    private Callback callback;
    private WindowManager.LayoutParams attrs = new WindowManager.LayoutParams();
    private int statusBarColor;
    private int navigationBarColor;

    public Window(Context context) {
        this.context = context;
    }

    public Window() {
        this(null);
    }

    public Context getContext() {
        return context;
    }

    public void setTitle(CharSequence title) {
        this.title = title != null ? title.toString() : null;
    }

    public void setTitle(int titleId) {
        this.title = "";
    }

    public CharSequence getTitle() {
        return title;
    }

    public void setContentView(View view) {
        this.contentView = view;
        getDecorView();
        if (decorContent != null) {
            decorContent.removeAllViews();
            if (view != null) {
                decorContent.addView(view);
            }
        }
    }

    public void setContentView(int layoutResID) {
        getDecorView();
    }

    public View getDecorView() {
        if (decorView == null) {
            android.widget.FrameLayout root = new android.widget.FrameLayout(context);
            android.widget.FrameLayout content = new android.widget.FrameLayout(context);
            content.setId(0x01020002);
            root.addView(content);
            decorContent = content;
            decorView = root;
        }
        return decorView;
    }

    public View getContentView() {
        return contentView;
    }

    public View findViewById(int id) {
        View root = getDecorView();
        View found = root.findViewById(id);
        if (found != null) {
            return found;
        }
        if (contentView == null) {
            return null;
        }
        return contentView.findViewById(id);
    }

    public boolean requestFeature(int featureId) {
        return true;
    }

    public Callback getCallback() {
        return callback;
    }

    public void setCallback(Callback callback) {
        this.callback = callback;
    }

    public void addFlags(int flags) {
        attrs.flags |= flags;
    }

    public void clearFlags(int flags) {
        attrs.flags &= ~flags;
    }

    public void setFlags(int flags, int mask) {
        attrs.flags = (attrs.flags & ~mask) | (flags & mask);
    }

    public WindowManager.LayoutParams getAttributes() {
        return attrs;
    }

    public void setAttributes(WindowManager.LayoutParams a) {
        if (a != null) {
            this.attrs = a;
        }
    }

    public void setBackgroundDrawable(android.graphics.drawable.Drawable drawable) {}

    public View peekDecorView() {
        return decorView;
    }

    public void setStatusBarColor(int color) {
        this.statusBarColor = color;
    }

    public void setNavigationBarColor(int color) {
        this.navigationBarColor = color;
    }

    public int getNavigationBarColor() {
        return navigationBarColor;
    }

    public int getStatusBarColor() {
        return statusBarColor;
    }

    public boolean hasFeature(int featureId) {
        return false;
    }

    public void setLayout(int width, int height) {
        attrs.width = width;
        attrs.height = height;
    }

    public boolean superDispatchKeyEvent(KeyEvent event) {
        return false;
    }

    public void setDecorFitsSystemWindows(boolean decorFitsSystemWindows) {}

    public WindowInsetsController getInsetsController() {
        return null;
    }
}
