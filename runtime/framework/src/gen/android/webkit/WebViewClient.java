package android.webkit;

import android.graphics.Bitmap;
import android.os.Message;
import android.view.KeyEvent;

public class WebViewClient {
    public static final int ERROR_UNKNOWN = -1;
    public static final int ERROR_HOST_LOOKUP = -2;
    public static final int ERROR_UNSUPPORTED_AUTH_SCHEME = -3;
    public static final int ERROR_AUTHENTICATION = -4;
    public static final int ERROR_PROXY_AUTHENTICATION = -5;
    public static final int ERROR_CONNECT = -6;
    public static final int ERROR_IO = -7;
    public static final int ERROR_TIMEOUT = -8;
    public static final int ERROR_REDIRECT_LOOP = -9;
    public static final int ERROR_UNSUPPORTED_SCHEME = -10;
    public static final int ERROR_FAILED_SSL_HANDSHAKE = -11;
    public static final int ERROR_BAD_URL = -12;
    public static final int ERROR_FILE = -13;
    public static final int ERROR_FILE_NOT_FOUND = -14;
    public static final int ERROR_TOO_MANY_REQUESTS = -15;
    public static final int ERROR_UNSAFE_RESOURCE = -16;

    public WebViewClient() {}

    public boolean shouldOverrideUrlLoading(WebView view, String url) {
        return false;
    }

    public boolean shouldOverrideUrlLoading(WebView view, WebResourceRequest request) {
        return request != null && request.getUrl() != null
                ? shouldOverrideUrlLoading(view, request.getUrl().toString())
                : false;
    }

    public void onPageStarted(WebView view, String url, Bitmap favicon) {}

    public void onPageFinished(WebView view, String url) {}

    public void onLoadResource(WebView view, String url) {}

    public void onPageCommitVisible(WebView view, String url) {}

    public WebResourceResponse shouldInterceptRequest(WebView view, String url) {
        return null;
    }

    public WebResourceResponse shouldInterceptRequest(WebView view, WebResourceRequest request) {
        if (request != null && request.getUrl() != null) {
            return shouldInterceptRequest(view, request.getUrl().toString());
        }
        return null;
    }

    public void onTooManyRedirects(WebView view, Message cancelMsg, Message continueMsg) {}

    public void onReceivedError(WebView view, int errorCode, String description, String failingUrl) {}

    public void onReceivedError(WebView view, WebResourceRequest request, WebResourceError error) {}

    public void onReceivedHttpError(WebView view, WebResourceRequest request, WebResourceResponse errorResponse) {}

    public void onReceivedSslError(WebView view, Object handler, Object error) {}

    public void onFormResubmission(WebView view, Message dontResend, Message resend) {}

    public void doUpdateVisitedHistory(WebView view, String url, boolean isReload) {}

    public void onReceivedClientCertRequest(WebView view, Object request) {}

    public void onReceivedHttpAuthRequest(WebView view, Object handler, String host, String realm) {}

    public boolean shouldOverrideKeyEvent(WebView view, KeyEvent event) {
        return false;
    }

    public void onUnhandledKeyEvent(WebView view, KeyEvent event) {}

    public void onScaleChanged(WebView view, float oldScale, float newScale) {}

    public void onReceivedLoginRequest(WebView view, String realm, String account, String args) {}

    public boolean onRenderProcessGone(WebView view, RenderProcessGoneDetail detail) {
        return false;
    }

    public void onSafeBrowsingHit(WebView view, WebResourceRequest request, int threatType, Object callback) {}
}
