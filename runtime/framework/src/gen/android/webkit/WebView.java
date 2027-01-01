package android.webkit;

public class WebView {
    public WebView(android.content.Context p0) {}
    public void addJavascriptInterface(java.lang.Object p0, java.lang.String p1) {}
    public void destroy() {}
    public void evaluateJavascript(java.lang.String p0, android.webkit.ValueCallback p1) {}
    public android.os.Handler getHandler() { return null; }
    public android.webkit.WebSettings getSettings() { return null; }
    public java.lang.String getTitle() { return null; }
    public void loadData(java.lang.String p0, java.lang.String p1, java.lang.String p2) {}
    public void loadDataWithBaseURL(java.lang.String p0, java.lang.String p1, java.lang.String p2, java.lang.String p3, java.lang.String p4) {}
    public void loadUrl(java.lang.String p0) {}
    public void onAttachedToWindow() {}
    public void onDetachedFromWindow() {}
    public void onDraw(android.graphics.Canvas p0) {}
    public boolean onGenericMotionEvent(android.view.MotionEvent p0) { return false; }
    public void onMeasure(int p0, int p1) {}
    public void onPause() {}
    public void onResume() {}
    public boolean onTouchEvent(android.view.MotionEvent p0) { return false; }
    public void removeJavascriptInterface(java.lang.String p0) {}
    public void setDownloadListener(android.webkit.DownloadListener p0) {}
    public void setLayoutParams(android.view.ViewGroup.LayoutParams p0) {}
    public void setWebViewClient(android.webkit.WebViewClient p0) {}
    public void stopLoading() {}
    public static class WebViewTransport {
        public void setWebView(android.webkit.WebView p0) {}
    }
}
