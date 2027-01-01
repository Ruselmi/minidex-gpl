package android.app;

import android.content.Context;
import android.content.res.Configuration;

public class Application extends Context {
    public interface ActivityLifecycleCallbacks {
        void onActivityCreated(Activity activity, android.os.Bundle savedInstanceState);

        void onActivityStarted(Activity activity);

        void onActivityResumed(Activity activity);

        void onActivityPaused(Activity activity);

        void onActivityStopped(Activity activity);

        void onActivitySaveInstanceState(Activity activity, android.os.Bundle outState);

        void onActivityDestroyed(Activity activity);
    }

    public interface ComponentCallbacks2 {}

    private Context baseContext;

    public Application() {}

    public void onCreate() {}

    public void onTerminate() {}

    public void onConfigurationChanged(Configuration newConfig) {}

    public void onLowMemory() {}

    public void onTrimMemory(int level) {}

    public void attachBaseContext(Context base) {
        this.baseContext = base;
    }

    public Context getBaseContext() {
        return baseContext != null ? baseContext : this;
    }

    @Override
    public Context getApplicationContext() {
        return this;
    }

    public void registerActivityLifecycleCallbacks(ActivityLifecycleCallbacks callback) {}

    public void unregisterActivityLifecycleCallbacks(ActivityLifecycleCallbacks callback) {}

    public static java.lang.String getProcessName() { return null; }
}
