package android.webkit;

/**
 * The process's service workers. Capacitor's bridge sets a client on every start.
 *
 * <p>ponytail: the client and settings are only kept: a service worker's own requests go to
 * the network unasked. The helper would offer them through a request context handler (they
 * have no browser) and {@code Event::InterceptRequest}; add that when an app's worker needs it.
 */
public abstract class ServiceWorkerController {
    @Deprecated public ServiceWorkerController() {
    }
    public static android.webkit.ServiceWorkerController getInstance() {
        return Instance.CONTROLLER;
    }
    public abstract android.webkit.ServiceWorkerWebSettings getServiceWorkerWebSettings();
    public abstract void setServiceWorkerClient(android.webkit.ServiceWorkerClient p0);

    private static final class Instance extends ServiceWorkerController {
        static final Instance CONTROLLER = new Instance();

        private final Settings mSettings = new Settings();
        private volatile ServiceWorkerClient mClient;

        @Override
        public ServiceWorkerWebSettings getServiceWorkerWebSettings() {
            return mSettings;
        }

        @Override
        public void setServiceWorkerClient(ServiceWorkerClient client) {
            mClient = client;
        }
    }

    /** Defaults as Chromium's {@code AwServiceWorkerSettings}. */
    private static final class Settings extends ServiceWorkerWebSettings {
        private int mCacheMode = WebSettings.LOAD_DEFAULT;
        private boolean mAllowContentAccess = true;
        private boolean mAllowFileAccess = true;
        private boolean mBlockNetworkLoads;

        @Override
        public synchronized boolean getAllowContentAccess() {
            return mAllowContentAccess;
        }

        @Override
        public synchronized boolean getAllowFileAccess() {
            return mAllowFileAccess;
        }

        @Override
        public synchronized boolean getBlockNetworkLoads() {
            return mBlockNetworkLoads;
        }

        @Override
        public synchronized int getCacheMode() {
            return mCacheMode;
        }

        @Override
        public synchronized void setAllowContentAccess(boolean allow) {
            mAllowContentAccess = allow;
        }

        @Override
        public synchronized void setAllowFileAccess(boolean allow) {
            mAllowFileAccess = allow;
        }

        @Override
        public synchronized void setBlockNetworkLoads(boolean block) {
            mBlockNetworkLoads = block;
        }

        @Override
        public synchronized void setCacheMode(int mode) {
            mCacheMode = mode;
        }
    }
}
