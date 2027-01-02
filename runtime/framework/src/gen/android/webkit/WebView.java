package android.webkit;

import android.content.Context;
import android.graphics.Bitmap;
import android.os.Handler;
import android.util.AttributeSet;
import android.view.Surface;
import android.view.View;
import android.view.ViewGroup;

import java.util.ArrayList;
import java.util.HashMap;
import java.util.List;
import java.util.Map;

public class WebView extends View {
    public static final int RENDERER_PRIORITY_BOUND = 1;
    public static final int RENDERER_PRIORITY_IMPORTANT = 2;

    private final WebSettings settings = new WebSettings();
    private WebViewClient webViewClient;
    private WebChromeClient webChromeClient;
    private DownloadListener downloadListener;
    private final HashMap<String, Object> javascriptInterfaces = new HashMap<String, Object>();
    private final List<String> loadedUrls = new ArrayList<String>();
    private String url;
    private String originalUrl;
    private String title = "";
    private String lastHtml;
    private int progress = 100;
    private int scrollX;
    private int scrollY;
    private boolean destroyed;
    private boolean attached;
    private boolean paused;
    private Handler handler;

    public WebView(Context context) {
        super(context);
    }

    public WebView(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public WebView(Context context, AttributeSet attrs, int defStyleAttr) {
        super(context, attrs, defStyleAttr);
    }

    public WebSettings getSettings() {
        return settings;
    }

    public void setWebViewClient(WebViewClient client) {
        webViewClient = client;
    }

    public WebViewClient getWebViewClient() {
        return webViewClient;
    }

    public void setWebChromeClient(WebChromeClient client) {
        webChromeClient = client;
    }

    public WebChromeClient getWebChromeClient() {
        return webChromeClient;
    }

    public void setDownloadListener(DownloadListener listener) {
        downloadListener = listener;
    }

    public void addJavascriptInterface(Object object, String name) {
        if (name != null) {
            javascriptInterfaces.put(name, object);
        }
    }

    public void removeJavascriptInterface(String name) {
        javascriptInterfaces.remove(name);
    }

    public boolean hasJavascriptInterface(String name) {
        return javascriptInterfaces.containsKey(name);
    }

    public void loadUrl(String url) {
        this.url = url;
        this.originalUrl = url;
        if (url != null) {
            loadedUrls.add(url);
        }
        progress = 100;
    }

    public void loadUrl(String url, Map<String, String> additionalHttpHeaders) {
        loadUrl(url);
    }

    public void postUrl(String url, byte[] postData) {
        loadUrl(url);
    }

    public void loadData(String data, String mimeType, String encoding) {
        lastHtml = data;
        progress = 100;
    }

    public void loadDataWithBaseURL(String baseUrl, String data, String mimeType, String encoding, String historyUrl) {
        lastHtml = data;
        url = baseUrl;
        progress = 100;
    }

    public void reload() {
        if (url != null) {
            loadedUrls.add(url);
        }
    }

    public void stopLoading() {
        paused = false;
    }

    public void evaluateJavascript(String script, ValueCallback<String> resultCallback) {
        if (resultCallback != null) {
            resultCallback.onReceiveValue("null");
        }
    }

    public String getUrl() {
        return url;
    }

    public String getOriginalUrl() {
        return originalUrl;
    }

    public String getTitle() {
        return title;
    }

    public Bitmap getFavicon() {
        return null;
    }

    public int getProgress() {
        return progress;
    }

    public boolean canGoBack() {
        return loadedUrls.size() > 1;
    }

    public boolean canGoForward() {
        return false;
    }

    public void goBack() {
        if (canGoBack()) {
            loadedUrls.remove(loadedUrls.size() - 1);
            url = loadedUrls.get(loadedUrls.size() - 1);
        }
    }

    public void goForward() {}

    public void goBackOrForward(int steps) {}

    public void clearHistory() {
        loadedUrls.clear();
        if (url != null) {
            loadedUrls.add(url);
        }
    }

    public void clearCache(boolean includeDiskFiles) {}

    public void clearFormData() {}

    public void clearSslPreferences() {}

    public void destroy() {
        destroyed = true;
        javascriptInterfaces.clear();
    }

    public boolean isDestroyed() {
        return destroyed;
    }

    public Handler getHandler() {
        if (handler == null) {
            handler = new Handler();
        }
        return handler;
    }

    public void onPause() {
        paused = true;
    }

    public void onResume() {
        paused = false;
    }

    public boolean isPaused() {
        return paused;
    }

    public void pauseTimers() {}

    public void resumeTimers() {}

    public void onAttachedToWindow() {
        attached = true;
    }

    public void onDetachedFromWindow() {
        attached = false;
    }

    public boolean isAttachedToWindow() {
        return attached;
    }

    public void onDraw(android.graphics.Canvas canvas) {}

    public void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        setMeasuredDimension(
                View.MeasureSpec.getSize(widthMeasureSpec), View.MeasureSpec.getSize(heightMeasureSpec));
    }

    public boolean onTouchEvent(android.view.MotionEvent event) {
        return false;
    }

    public boolean onGenericMotionEvent(android.view.MotionEvent event) {
        return false;
    }

    public void setLayoutParams(ViewGroup.LayoutParams params) {
        super.setLayoutParams(params);
    }

    public int getScrollX() {
        return scrollX;
    }

    public int getScrollY() {
        return scrollY;
    }

    public void setScrollX(int value) {
        scrollX = value;
    }

    public void setScrollY(int value) {
        scrollY = value;
    }

    public void setBackgroundColor(int color) {}

    public void setInitialScale(int scaleInPercent) {}

    public void setVerticalScrollBarEnabled(boolean verticalScrollBarEnabled) {}

    public void setHorizontalScrollBarEnabled(boolean horizontalScrollBarEnabled) {}

    public static void setWebContentsDebuggingEnabled(boolean enabled) {}

    public static void clearClientCertPreferences(Runnable onCleared) {
        if (onCleared != null) {
            onCleared.run();
        }
    }

    public static String getDefaultUserAgent(Context context) {
        return WebSettings.getDefaultUserAgent(context);
    }

    public void setPictureInPictureParams(Object params) {}

    public void onWindowVisibilityChanged(int visibility) {}

    public static class WebViewTransport {
        private WebView webView;

        public WebViewTransport() {}

        public void setWebView(WebView webview) {
            this.webView = webview;
        }

        public WebView getWebView() {
            return webView;
        }
    }
}
