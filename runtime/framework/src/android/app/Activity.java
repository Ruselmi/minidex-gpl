package android.app;

import android.content.Context;
import android.content.Intent;
import android.content.res.Resources;
import android.os.Bundle;
import android.view.LayoutInflater;
import android.view.View;
import android.view.Window;

public class Activity extends Context implements Window.Callback {
    private View contentView;
    private Intent intent = new Intent();
    private boolean finished;
    private boolean destroyed;
    private Window window;
    private LayoutInflater layoutInflater;
    private Application application;
    private int resultCode;
    private Intent resultIntent;

    public Activity() {}

    public void attachBaseContext(Context base) {}

    public void onCreate(Bundle savedInstanceState) {}
    public void onStart() {}
    public void onRestart() {}
    public void onResume() {}
    public void onPostResume() {}
    public void onPause() {}
    public void onStop() {}
    public void onDestroy() {
        destroyed = true;
    }
    public void onSaveInstanceState(Bundle outState) {}
    public void onPostCreate(Bundle savedInstanceState) {}
    public void onNewIntent(Intent intent) {}
    public void onConfigurationChanged(android.content.res.Configuration newConfig) {}
    public void onActivityResult(int requestCode, int resultCode, Intent data) {}
    public void onBackPressed() {}
    public void onUserInteraction() {}
    public void onUserLeaveHint() {}
    public void onTrimMemory(int level) {}

    public LayoutInflater getLayoutInflater() {
        if (layoutInflater == null) {
            layoutInflater = LayoutInflater.from(this);
        }
        return layoutInflater;
    }

    public android.view.MenuInflater getMenuInflater() {
        return new android.view.MenuInflater(this);
    }

    public Application getApplication() {
        if (application == null) {
            application = new Application();
        }
        return application;
    }

    public void setResult(int resultCode) {
        this.resultCode = resultCode;
    }

    public void setResult(int resultCode, Intent data) {
        this.resultCode = resultCode;
        this.resultIntent = data;
    }

    public int getResultCode() {
        return resultCode;
    }

    public Intent getResultIntent() {
        return resultIntent;
    }

    public Object getLastNonConfigurationInstance() {
        return null;
    }

    public Intent getParentActivityIntent() {
        return null;
    }

    public boolean navigateUpTo(Intent upIntent) {
        return false;
    }

    public boolean shouldUpRecreateTask(Intent targetIntent) {
        return false;
    }

    public void onTitleChanged(CharSequence title, int color) {}

    public void setTheme(int resid) {}

    public void setRequestedOrientation(int requestedOrientation) {}

    public void setFinishOnTouchOutside(boolean finish) {}

    public void overridePendingTransition(int enterAnim, int exitAnim) {}

    public boolean isDestroyed() {
        return destroyed;
    }

    public boolean isChangingConfigurations() {
        return false;
    }

    public boolean isChild() {
        return false;
    }

    public boolean isInMultiWindowMode() {
        return false;
    }

    public void closeOptionsMenu() {}

    public void openOptionsMenu() {}

    public void invalidateOptionsMenu() {}

    public void recreate() {}

    public void finishAffinity() {
        finish();
    }

    public void reportFullyDrawn() {}

    public void requestPermissions(String[] permissions, int requestCode) {}

    public boolean shouldShowRequestPermissionRationale(String permission) {
        return false;
    }

    public Resources getResources() {
        return new Resources();
    }

    public Object getSystemService(String name) {
        if (name != null && name.equals(LAYOUT_INFLATER_SERVICE)) {
            return LayoutInflater.from(this);
        }
        if (name != null && name.equals(INPUT_METHOD_SERVICE)) {
            return new android.view.inputmethod.InputMethodManager();
        }
        if (name != null && name.equals(WINDOW_SERVICE)) {
            return new android.view.WindowManagerImpl();
        }
        if (name != null && name.equals(ACTIVITY_SERVICE)) {
            return new ActivityManager();
        }
        if (name != null && name.equals(VIBRATOR_SERVICE)) {
            return new android.os.Vibrator();
        }
        if (name != null && name.equals(VIBRATOR_MANAGER_SERVICE)) {
            return new android.os.VibratorManager();
        }
        if (name != null && name.equals(CONNECTIVITY_SERVICE)) {
            return new android.net.ConnectivityManager();
        }
        if (name != null && name.equals(TELEPHONY_SERVICE)) {
            return new android.telephony.TelephonyManager();
        }
        if (name != null && name.equals(LOCATION_SERVICE)) {
            return new android.location.LocationManager();
        }
        return super.getSystemService(name);
    }

    public Window getWindow() {
        if (window == null) {
            window = new Window(this);
            window.setCallback(this);
        }
        return window;
    }

    public void setTitle(CharSequence title) {
        getWindow().setTitle(title);
    }

    public void setTitle(int titleId) {
        getWindow().setTitle(titleId);
    }

    public boolean requestWindowFeature(int featureId) {
        return true;
    }

    public ActionBar getActionBar() {
        return null;
    }

    public CharSequence getTitle() {
        return getWindow().getTitle();
    }

    public void startActivity(Intent intent) {}

    public void startActivityForResult(Intent intent, int requestCode) {
        startActivityForResult(intent, requestCode, null);
    }

    public void startActivityForResult(Intent intent, int requestCode, Bundle options) {}

    public void runOnUiThread(Runnable action) {
        if (action != null) {
            action.run();
        }
    }

    public native void setContentView(int layoutResID);

    public void setContentView(View view) {
        this.contentView = view;
    }

    public void setContentView(View view, android.view.ViewGroup.LayoutParams params) {
        setContentView(view);
    }

    public View findViewById(int id) {
        if (contentView == null) {
            return null;
        }
        return contentView.findViewById(id);
    }

    public Intent getIntent() {
        return intent;
    }

    public void setIntent(Intent intent) {
        this.intent = intent;
    }

    public void finish() {
        finished = true;
    }

    public boolean isFinishing() {
        return finished;
    }

    public boolean dispatchKeyEvent(android.view.KeyEvent event) {
        return false;
    }

    public boolean dispatchKeyShortcutEvent(android.view.KeyEvent event) {
        return false;
    }

    public boolean dispatchTouchEvent(android.view.MotionEvent event) {
        return false;
    }

    public boolean dispatchTrackballEvent(android.view.MotionEvent event) {
        return false;
    }

    public boolean dispatchGenericMotionEvent(android.view.MotionEvent event) {
        return false;
    }

    public boolean dispatchPopulateAccessibilityEvent(android.view.accessibility.AccessibilityEvent event) {
        return false;
    }

    public View onCreatePanelView(int featureId) {
        return null;
    }

    public boolean onCreatePanelMenu(int featureId, android.view.Menu menu) {
        return false;
    }

    public boolean onPreparePanel(int featureId, View view, android.view.Menu menu) {
        return false;
    }

    public boolean onMenuOpened(int featureId, android.view.Menu menu) {
        return false;
    }

    public boolean onMenuItemSelected(int featureId, android.view.MenuItem item) {
        return false;
    }

    public void onWindowAttributesChanged(android.view.WindowManager.LayoutParams attrs) {}

    public void onContentChanged() {}

    public void onWindowFocusChanged(boolean hasFocus) {}

    public void onAttachedToWindow() {}

    public void onDetachedFromWindow() {}

    public void onPanelClosed(int featureId, android.view.Menu menu) {}

    public boolean onSearchRequested() {
        return false;
    }

    public boolean onSearchRequested(android.view.SearchEvent searchEvent) {
        return false;
    }

    public android.view.ActionMode onWindowStartingActionMode(android.view.ActionMode.Callback callback) {
        return null;
    }

    public android.view.ActionMode onWindowStartingActionMode(android.view.ActionMode.Callback callback, int type) {
        return null;
    }

    public void onActionModeStarted(android.view.ActionMode mode) {}

    public void onActionModeFinished(android.view.ActionMode mode) {}

    public boolean onPointerCaptureChanged(boolean hasCapture) {
        return false;
    }

    public void onProvideKeyboardShortcuts(
            java.util.List<android.view.KeyboardShortcutGroup> data, android.view.Menu menu, int deviceId) {}

    public android.content.ComponentName getComponentName() {
        return new android.content.ComponentName(this, getClass());
    }

    public android.app.FragmentManager getFragmentManager() {
        return new android.app.FragmentManager();
    }

    public android.view.WindowManager getWindowManager() {
        return new android.view.WindowManagerImpl();
    }

    public android.view.Display getDisplay() {
        return new android.view.Display();
    }

    public void registerActivityLifecycleCallbacks(Application.ActivityLifecycleCallbacks callback) {}

    public void onKeyUp(int keyCode, android.view.KeyEvent event) {}

    public void onKeyDown(int keyCode, android.view.KeyEvent event) {}

    public void onKeyLongPress(int keyCode, android.view.KeyEvent event) {}

    public void startIntentSenderForResult(
            android.content.IntentSender intent, int requestCode, Intent fillInIntent,
            int flagsMask, int flagsValues, int extraFlags) {}

    public void startIntentSenderForResult(
            android.content.IntentSender intent, int requestCode, Intent fillInIntent,
            int flagsMask, int flagsValues, int extraFlags, Bundle options) {}

    public android.window.OnBackInvokedDispatcher getOnBackInvokedDispatcher() {
        if (backInvokedDispatcher == null) {
            backInvokedDispatcher = new android.window.OnBackInvokedDispatcherImpl();
        }
        return backInvokedDispatcher;
    }

    private android.window.OnBackInvokedDispatcher backInvokedDispatcher;

    public android.view.DragAndDropPermissions requestDragAndDropPermissions(android.view.DragEvent event) {
        return null;
    }

    public void dump(java.lang.String p0, java.io.FileDescriptor p1, java.io.PrintWriter p2, java.lang.String[] p3) {}
    public void onCreateContextMenu(android.view.ContextMenu p0, android.view.View p1, android.view.ContextMenu.ContextMenuInfo p2) {}
    public android.view.View onCreateView(android.view.View p0, java.lang.String p1, android.content.Context p2, android.util.AttributeSet p3) { return null; }
    public android.view.View onCreateView(java.lang.String p0, android.content.Context p1, android.util.AttributeSet p2) { return null; }
    public void onMultiWindowModeChanged(boolean p0, android.content.res.Configuration p1) {}
    public void onPictureInPictureModeChanged(boolean p0, android.content.res.Configuration p1) {}
    public void onRequestPermissionsResult(int p0, java.lang.String[] p1, int[] p2) {}
}
