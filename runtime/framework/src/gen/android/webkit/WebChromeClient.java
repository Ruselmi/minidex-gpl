package android.webkit;

import android.graphics.Bitmap;
import android.net.Uri;
import android.os.Message;
import android.view.View;

public class WebChromeClient {
    public WebChromeClient() {}

    public void onProgressChanged(WebView view, int newProgress) {}

    public void onReceivedTitle(WebView view, String title) {}

    public void onReceivedIcon(WebView view, Bitmap icon) {}

    public void onReceivedTouchIconUrl(WebView view, String url, boolean precomposed) {}

    public void onShowCustomView(View view, CustomViewCallback callback) {}

    public void onHideCustomView() {}

    public boolean onCreateWindow(WebView view, boolean isDialog, boolean isUserGesture, Message resultMsg) {
        return false;
    }

    public void onRequestFocus(WebView view) {}

    public void onCloseWindow(WebView window) {}

    public boolean onJsAlert(WebView view, String url, String message, JsResult result) {
        return false;
    }

    public boolean onJsConfirm(WebView view, String url, String message, JsResult result) {
        return false;
    }

    public boolean onJsPrompt(WebView view, String url, String message, String defaultValue, JsPromptResult result) {
        return false;
    }

    public boolean onJsBeforeUnload(WebView view, String url, String message, JsResult result) {
        return false;
    }

    public void onGeolocationPermissionsShowPrompt(String origin, GeolocationPermissions.Callback callback) {}

    public void onGeolocationPermissionsHidePrompt() {}

    public void onPermissionRequest(Object request) {}

    public void onPermissionRequestCanceled(Object request) {}

    public boolean onConsoleMessage(ConsoleMessage consoleMessage) {
        return false;
    }

    public boolean onConsoleMessage(String message, int lineNumber, String sourceID) {
        return false;
    }

    public Bitmap getDefaultVideoPoster() {
        return null;
    }

    public View getVideoLoadingProgressView() {
        return null;
    }

    public void onHideCustomView(Object callback) {}

    public boolean onShowFileChooser(WebView webView, FileChooserParams fileChooserParams, ValueCallback<Uri[]> filePathCallback) {
        return false;
    }

    public interface CustomViewCallback {
        void onCustomViewHidden();
    }

    public static abstract class FileChooserParams {
        public static final int MODE_OPEN = 0;
        public static final int MODE_OPEN_MULTIPLE = 1;
        public static final int MODE_OPEN_FOLDER = 2;
        public static final int MODE_SAVE = 3;

        public FileChooserParams() {}

        public abstract String[] getAcceptTypes();

        public abstract String getFilenameHint();

        public abstract int getMode();

        public abstract String getTitle();

        public abstract Uri[] parseResult(int resultCode);

        public abstract boolean isCaptureEnabled();

        public static Uri[] parseResult(int resultCode, android.content.Intent data) {
            return null;
        }
    }
}
