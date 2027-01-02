package androidx.core.content;

import android.content.Context;
import android.content.Intent;
import android.content.res.ColorStateList;
import android.graphics.drawable.Drawable;
import android.os.Bundle;
import java.util.concurrent.Executor;

public class ContextCompat {
    protected ContextCompat() {
    }

    public static int checkSelfPermission(Context context, String permission) {
        return context.checkSelfPermission(permission);
    }

    public static int checkCallingOrSelfPermission(Context context, String permission) {
        return context.checkCallingOrSelfPermission(permission);
    }

    public static int getColor(Context context, int id) {
        return context.getColor(id);
    }

    public static ColorStateList getColorStateList(Context context, int id) {
        return context.getResources().getColorStateList(id);
    }

    public static Drawable getDrawable(Context context, int id) {
        return context.getDrawable(id);
    }

    public static void startActivity(Context context, Intent intent, Bundle options) {
        if (options == null) {
            context.startActivity(intent);
        } else {
            context.startActivity(intent, options);
        }
    }

    public static void startActivities(Context context, Intent[] intents, Bundle options) {
        context.startActivities(intents, options);
    }

    public static void startForegroundService(Context context, Intent intent) {
        context.startForegroundService(intent);
    }

    public static <T> T getSystemService(Context context, Class<T> serviceClass) {
        return (T) context.getSystemService(serviceClass);
    }

    public static String getSystemServiceName(Context context, Class<?> serviceClass) {
        return context.getSystemServiceName(serviceClass);
    }

    public static Executor getMainExecutor(Context context) {
        return context.getMainExecutor();
    }

    public static Context getApplicationContext(Context context) {
        return context.getApplicationContext();
    }
}
