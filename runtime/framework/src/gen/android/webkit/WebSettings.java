package android.webkit;

import android.content.Context;

public class WebSettings {
    public static final int LOAD_DEFAULT = -1;
    public static final int LOAD_NORMAL = 0;
    public static final int LOAD_CACHE_ELSE_NETWORK = 1;
    public static final int LOAD_NO_CACHE = 2;
    public static final int LOAD_CACHE_ONLY = 3;

    public static final int MIXED_CONTENT_ALWAYS_ALLOW = 0;
    public static final int MIXED_CONTENT_NEVER_ALLOW = 1;
    public static final int MIXED_CONTENT_COMPATIBILITY_MODE = 2;

    public static final int FORCE_DARK_OFF = 0;
    public static final int FORCE_DARK_ON = 1;
    public static final int FORCE_DARK_AUTO = 2;

    public static final int WEBVIEW_ZOOM_OFF = 0;
    public static final int WEBVIEW_ZOOM_ON = 1;

    private boolean javaScriptEnabled;
    private boolean javaScriptCanOpenWindowsAutomatically;
    private boolean domStorageEnabled;
    private boolean databaseEnabled;
    private boolean allowFileAccess = true;
    private boolean allowContentAccess = true;
    private boolean allowFileAccessFromFileURLs;
    private boolean allowUniversalAccessFromFileURLs;
    private boolean builtInZoomControls;
    private boolean displayZoomControls = true;
    private boolean supportZoom = true;
    private boolean supportMultipleWindows;
    private boolean useWideViewPort;
    private boolean loadWithOverviewMode;
    private boolean mediaPlaybackRequiresUserGesture = true;
    private boolean savePassword;
    private boolean loadsImagesAutomatically = true;
    private boolean blockNetworkImage;
    private boolean blockNetworkLoads;
    private boolean geolocationEnabled;
    private boolean safeBrowsingEnabled = true;
    private boolean offscreenPreRaster;
    private boolean algorithmEnabled = true;
    private int mixedContentMode = MIXED_CONTENT_NEVER_ALLOW;
    private int textZoom = 100;
    private int cacheMode = LOAD_DEFAULT;
    private int forceDark = FORCE_DARK_OFF;
    private String userAgentString;
    private String defaultTextEncodingName = "UTF-8";
    private String databasePath;
    private String layoutAlgorithm;
    private static String defaultUserAgent =
            "Mozilla/5.0 (Linux; Android 14; MiniDex) AppleWebKit/537.36 (KHTML, like Gecko) Version/4.0 Mobile Safari/537.36";

    public WebSettings() {}

    public static String getDefaultUserAgent(Context context) {
        return defaultUserAgent;
    }

    public boolean getJavaScriptEnabled() {
        return javaScriptEnabled;
    }

    public void setJavaScriptEnabled(boolean enabled) {
        javaScriptEnabled = enabled;
    }

    public boolean getJavaScriptCanOpenWindowsAutomatically() {
        return javaScriptCanOpenWindowsAutomatically;
    }

    public void setJavaScriptCanOpenWindowsAutomatically(boolean enabled) {
        javaScriptCanOpenWindowsAutomatically = enabled;
    }

    public boolean getDomStorageEnabled() {
        return domStorageEnabled;
    }

    public void setDomStorageEnabled(boolean enabled) {
        domStorageEnabled = enabled;
    }

    public boolean getDatabaseEnabled() {
        return databaseEnabled;
    }

    public void setDatabaseEnabled(boolean enabled) {
        databaseEnabled = enabled;
    }

    public String getDatabasePath() {
        return databasePath;
    }

    public void setDatabasePath(String path) {
        databasePath = path;
    }

    public boolean getAllowFileAccess() {
        return allowFileAccess;
    }

    public void setAllowFileAccess(boolean allow) {
        allowFileAccess = allow;
    }

    public boolean getAllowContentAccess() {
        return allowContentAccess;
    }

    public void setAllowContentAccess(boolean allow) {
        allowContentAccess = allow;
    }

    public boolean getAllowFileAccessFromFileURLs() {
        return allowFileAccessFromFileURLs;
    }

    public void setAllowFileAccessFromFileURLs(boolean allow) {
        allowFileAccessFromFileURLs = allow;
    }

    public boolean getAllowUniversalAccessFromFileURLs() {
        return allowUniversalAccessFromFileURLs;
    }

    public void setAllowUniversalAccessFromFileURLs(boolean allow) {
        allowUniversalAccessFromFileURLs = allow;
    }

    public boolean getBuiltInZoomControls() {
        return builtInZoomControls;
    }

    public void setBuiltInZoomControls(boolean enabled) {
        builtInZoomControls = enabled;
    }

    public boolean getDisplayZoomControls() {
        return displayZoomControls;
    }

    public void setDisplayZoomControls(boolean enabled) {
        displayZoomControls = enabled;
    }

    public boolean getSupportZoom() {
        return supportZoom;
    }

    public void setSupportZoom(boolean support) {
        supportZoom = support;
    }

    public boolean supportZoom() {
        return supportZoom;
    }

    public boolean supportMultipleWindows() {
        return supportMultipleWindows;
    }

    public void setSupportMultipleWindows(boolean support) {
        supportMultipleWindows = support;
    }

    public boolean getUseWideViewPort() {
        return useWideViewPort;
    }

    public void setUseWideViewPort(boolean use) {
        useWideViewPort = use;
    }

    public boolean getLoadWithOverviewMode() {
        return loadWithOverviewMode;
    }

    public void setLoadWithOverviewMode(boolean overview) {
        loadWithOverviewMode = overview;
    }

    public boolean getMediaPlaybackRequiresUserGesture() {
        return mediaPlaybackRequiresUserGesture;
    }

    public void setMediaPlaybackRequiresUserGesture(boolean require) {
        mediaPlaybackRequiresUserGesture = require;
    }

    public boolean getSavePassword() {
        return savePassword;
    }

    public void setSavePassword(boolean save) {
        savePassword = save;
    }

    public boolean getLoadsImagesAutomatically() {
        return loadsImagesAutomatically;
    }

    public void setLoadsImagesAutomatically(boolean flag) {
        loadsImagesAutomatically = flag;
    }

    public boolean getBlockNetworkImage() {
        return blockNetworkImage;
    }

    public void setBlockNetworkImage(boolean flag) {
        blockNetworkImage = flag;
    }

    public boolean getBlockNetworkLoads() {
        return blockNetworkLoads;
    }

    public void setBlockNetworkLoads(boolean flag) {
        blockNetworkLoads = flag;
    }

    public void setGeolocationEnabled(boolean flag) {
        geolocationEnabled = flag;
    }

    public boolean getGeolocationEnabled() {
        return geolocationEnabled;
    }

    public boolean getSafeBrowsingEnabled() {
        return safeBrowsingEnabled;
    }

    public void setSafeBrowsingEnabled(boolean enabled) {
        safeBrowsingEnabled = enabled;
    }

    public boolean getOffscreenPreRaster() {
        return offscreenPreRaster;
    }

    public void setOffscreenPreRaster(boolean enabled) {
        offscreenPreRaster = enabled;
    }

    public boolean getAlgorithmicDarkeningAllowed() {
        return algorithmEnabled;
    }

    public void setAlgorithmicDarkeningAllowed(boolean allow) {
        algorithmEnabled = allow;
    }

    public int getMixedContentMode() {
        return mixedContentMode;
    }

    public void setMixedContentMode(int mode) {
        mixedContentMode = mode;
    }

    public int getTextZoom() {
        return textZoom;
    }

    public void setTextZoom(int textZoom) {
        this.textZoom = textZoom;
    }

    public int getCacheMode() {
        return cacheMode;
    }

    public void setCacheMode(int mode) {
        cacheMode = mode;
    }

    public void setForceDark(int forceDark) {
        this.forceDark = forceDark;
    }

    public int getForceDark() {
        return forceDark;
    }

    public String getUserAgentString() {
        return userAgentString != null ? userAgentString : defaultUserAgent;
    }

    public void setUserAgentString(String ua) {
        userAgentString = ua;
    }

    public String getDefaultTextEncodingName() {
        return defaultTextEncodingName;
    }

    public void setDefaultTextEncodingName(String encoding) {
        defaultTextEncodingName = encoding;
    }

    public String getLayoutAlgorithm() {
        return layoutAlgorithm;
    }

    public void setLayoutAlgorithm(LayoutAlgorithm algorithm) {
        this.layoutAlgorithm = algorithm != null ? algorithm.name() : null;
    }

    public void setAppCacheEnabled(boolean flag) {}

    public void setAppCachePath(String appCachePath) {}

    public void setAppCacheMaxSize(long appCacheMaxSize) {}

    public enum LayoutAlgorithm {
        NORMAL,
        SINGLE_COLUMN,
        NARROW_COLUMNS,
        TEXT_AUTOSIZING
    }
}
