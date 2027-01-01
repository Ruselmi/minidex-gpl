package android.content;

import android.net.Uri;
import android.os.Bundle;
import android.os.Parcelable;

import java.io.Serializable;
import java.util.ArrayList;
import java.util.HashSet;
import java.util.Iterator;
import java.util.Set;

public class Intent implements Cloneable {
    public static String ACTION_MAIN = "android.intent.action.MAIN";
    public static String ACTION_VIEW = "android.intent.action.VIEW";
    public static String ACTION_EDIT = "android.intent.action.EDIT";
    public static String ACTION_SEND = "android.intent.action.SEND";
    public static String ACTION_SENDTO = "android.intent.action.SENDTO";
    public static String ACTION_SEND_MULTIPLE = "android.intent.action.SEND_MULTIPLE";
    public static String ACTION_DIAL = "android.intent.action.DIAL";
    public static String ACTION_CALL = "android.intent.action.CALL";
    public static String ACTION_ANSWER = "android.intent.action.ANSWER";
    public static String ACTION_SEARCH = "android.intent.action.SEARCH";
    public static String ACTION_WEB_SEARCH = "android.intent.action.WEB_SEARCH";
    public static String ACTION_DELETE = "android.intent.action.DELETE";
    public static String ACTION_BOOT_COMPLETED = "android.intent.action.BOOT_COMPLETED";
    public static String ACTION_PACKAGE_ADDED = "android.intent.action.PACKAGE_ADDED";
    public static String ACTION_PACKAGE_REMOVED = "android.intent.action.PACKAGE_REMOVED";
    public static String ACTION_PACKAGE_REPLACED = "android.intent.action.PACKAGE_REPLACED";
    public static String ACTION_PACKAGE_CHANGED = "android.intent.action.PACKAGE_CHANGED";
    public static String ACTION_PACKAGE_DATA_CLEARED = "android.intent.action.PACKAGE_DATA_CLEARED";
    public static String ACTION_MY_PACKAGE_REPLACED = "android.intent.action.MY_PACKAGE_REPLACED";
    public static String ACTION_TIME_TICK = "android.intent.action.TIME_TICK";
    public static String ACTION_TIME_CHANGED = "android.intent.action.TIME_SET";
    public static String ACTION_TIMEZONE_CHANGED = "android.intent.action.TIMEZONE_CHANGED";
    public static String ACTION_SCREEN_ON = "android.intent.action.SCREEN_ON";
    public static String ACTION_SCREEN_OFF = "android.intent.action.SCREEN_OFF";
    public static String ACTION_USER_PRESENT = "android.intent.action.USER_PRESENT";
    public static String ACTION_CONFIGURATION_CHANGED = "android.intent.action.CONFIGURATION_CHANGED";
    public static String ACTION_LOCALE_CHANGED = "android.intent.action.LOCALE_CHANGED";
    public static String ACTION_AIRPLANE_MODE_CHANGED = "android.intent.action.AIRPLANE_MODE";
    public static String ACTION_BATTERY_LOW = "android.intent.action.BATTERY_LOW";
    public static String ACTION_BATTERY_OKAY = "android.intent.action.BATTERY_OKAY";
    public static String ACTION_CLOSE_SYSTEM_DIALOGS = "android.intent.action.CLOSE_SYSTEM_DIALOGS";
    public static String ACTION_SHUTDOWN = "android.intent.action.ACTION_SHUTDOWN";
    public static String ACTION_DEVICE_STORAGE_LOW = "android.intent.action.DEVICE_STORAGE_LOW";
    public static String ACTION_DEVICE_STORAGE_OK = "android.intent.action.DEVICE_STORAGE_OK";
    public static String ACTION_CHOOSER = "android.intent.action.CHOOSER";

    public static String CATEGORY_DEFAULT = "android.intent.category.DEFAULT";
    public static String CATEGORY_LAUNCHER = "android.intent.category.LAUNCHER";
    public static String CATEGORY_HOME = "android.intent.category.HOME";
    public static String CATEGORY_BROWSABLE = "android.intent.category.BROWSABLE";
    public static String CATEGORY_ALTERNATIVE = "android.intent.category.ALTERNATIVE";
    public static String CATEGORY_SELECTED_ALTERNATIVE = "android.intent.category.SELECTED_ALTERNATIVE";
    public static String CATEGORY_TAB = "android.intent.category.TAB";
    public static String CATEGORY_INFO = "android.intent.category.INFO";
    public static String CATEGORY_OPENABLE = "android.intent.category.OPENABLE";
    public static String CATEGORY_APP_BROWSER = "android.intent.category.APP_BROWSER";
    public static String CATEGORY_APP_MARKET = "android.intent.category.APP_MARKET";
    public static String CATEGORY_VOICE = "android.intent.category.VOICE";

    public static String EXTRA_TEXT = "android.intent.extra.TEXT";
    public static String EXTRA_HTML_TEXT = "android.intent.extra.HTML_TEXT";
    public static String EXTRA_SUBJECT = "android.intent.extra.SUBJECT";
    public static String EXTRA_TITLE = "android.intent.extra.TITLE";
    public static String EXTRA_STREAM = "android.intent.extra.STREAM";
    public static String EXTRA_EMAIL = "android.intent.extra.EMAIL";
    public static String EXTRA_CC = "android.intent.extra.CC";
    public static String EXTRA_BCC = "android.intent.extra.BCC";
    public static String EXTRA_INTENT = "android.intent.extra.INTENT";
    public static String EXTRA_PACKAGES = "android.intent.extra.PACKAGES";
    public static String EXTRA_PACKAGE_NAME = "android.intent.extra.PACKAGE_NAME";
    public static String EXTRA_UID = "android.intent.extra.UID";
    public static String EXTRA_USER = "android.intent.extra.USER";
    public static String EXTRA_KEY_EVENT = "android.intent.extra.KEY_EVENT";
    public static String EXTRA_DONT_KILL_APP = "android.intent.extra.DONT_KILL_APP";
    public static String EXTRA_RETURN_RESULT = "android.intent.extra.RETURN_RESULT";
    public static String EXTRA_QUERY = "android.intent.extra.QUERY";
    public static String EXTRA_NOT_UNKNOWN_SOURCE = "android.intent.extra.NOT_UNKNOWN_SOURCE";
    public static String EXTRA_ORIGINATING_URI = "android.intent.extra.ORIGINATING_URI";
    public static String EXTRA_REFERRER = "android.intent.extra.REFERRER";
    public static String EXTRA_REQUEST_CODE = "android.intent.extra.REQUEST_CODE";
    public static String EXTRA_ALARM_COUNT = "android.intent.extra.ALARM_COUNT";
    public static String EXTRA_ALLOW_REPLACE = "android.intent.extra.ALLOW_REPLACE";
    public static String EXTRA_SHORTCUT_ID = "android.intent.extra.shortcut.ID";

    public static int FLAG_GRANT_READ_URI_PERMISSION = 0x00000001;
    public static int FLAG_GRANT_WRITE_URI_PERMISSION = 0x00000002;
    public static int FLAG_FROM_BACKGROUND = 0x00000004;
    public static int FLAG_DEBUG_LOG_RESOLUTION = 0x00000008;
    public static int FLAG_EXCLUDE_STOPPED_PACKAGES = 0x00000010;
    public static int FLAG_INCLUDE_STOPPED_PACKAGES = 0x00000020;
    public static int FLAG_GRANT_PERSISTABLE_URI_PERMISSION = 0x00000040;
    public static int FLAG_GRANT_PREFIX_URI_PERMISSION = 0x00000080;
    public static int FLAG_ACTIVITY_NO_HISTORY = 0x40000000;
    public static int FLAG_ACTIVITY_SINGLE_TOP = 0x20000000;
    public static int FLAG_ACTIVITY_NEW_TASK = 0x10000000;
    public static int FLAG_ACTIVITY_MULTIPLE_TASK = 0x08000000;
    public static int FLAG_ACTIVITY_CLEAR_TOP = 0x04000000;
    public static int FLAG_ACTIVITY_FORWARD_RESULT = 0x02000000;
    public static int FLAG_ACTIVITY_PREVIOUS_IS_TOP = 0x01000000;
    public static int FLAG_ACTIVITY_EXCLUDE_FROM_RECENTS = 0x00800000;
    public static int FLAG_ACTIVITY_BROUGHT_TO_FRONT = 0x00400000;
    public static int FLAG_ACTIVITY_RESET_TASK_IF_NEEDED = 0x00200000;
    public static int FLAG_ACTIVITY_LAUNCHED_FROM_HISTORY = 0x00100000;
    public static int FLAG_ACTIVITY_CLEAR_WHEN_TASK_RESET = 0x00080000;
    public static int FLAG_ACTIVITY_NEW_DOCUMENT = 0x00080000;
    public static int FLAG_ACTIVITY_NO_USER_ACTION = 0x00040000;
    public static int FLAG_ACTIVITY_REORDER_TO_FRONT = 0x00020000;
    public static int FLAG_ACTIVITY_NO_ANIMATION = 0x00010000;
    public static int FLAG_ACTIVITY_CLEAR_TASK = 0x00008000;
    public static int FLAG_ACTIVITY_TASK_ON_HOME = 0x00004000;
    public static int FLAG_ACTIVITY_RETAIN_IN_RECENTS = 0x00002000;
    public static int FLAG_ACTIVITY_LAUNCH_ADJACENT = 0x00001000;
    public static int FLAG_RECEIVER_REGISTERED_ONLY = 0x40000000;
    public static int FLAG_RECEIVER_REPLACE_PENDING = 0x20000000;
    public static int FLAG_RECEIVER_FOREGROUND = 0x10000000;
    public static int FLAG_RECEIVER_NO_ABORT = 0x08000000;
    public static int FLAG_RECEIVER_VISIBLE_TO_INSTANT_APPS = 0x20000000;
    public static int URI_ALLOW_UNSAFE = 0x00000004;
    public static int URI_ANDROID_APP_SCHEME = 0x00000002;
    public static int URI_INTENT_SCHEME = 0x00000001;

    private String action;
    private Uri data;
    private String type;
    private ComponentName component;
    private String packageName;
    private String identifier;
    private int flags;
    private ArrayList<String> categories;
    private Bundle extras = new Bundle();
    private Intent selector;

    public Intent() {}

    public Intent(Intent o) {
        if (o == null) {
            return;
        }
        this.action = o.action;
        this.data = o.data;
        this.type = o.type;
        this.component = o.component;
        this.packageName = o.packageName;
        this.identifier = o.identifier;
        this.flags = o.flags;
        if (o.categories != null) {
            this.categories = new ArrayList<String>();
            for (int i = 0; i < o.categories.size(); i++) {
                this.categories.add(o.categories.get(i));
            }
        }
        if (o.extras != null) {
            this.extras = new Bundle();
            this.extras.putAll(o.extras);
        }
        if (o.selector != null) {
            this.selector = new Intent(o.selector);
        }
    }

    public Intent(String action) {
        this.action = action;
    }

    public Intent(String action, Uri uri) {
        this.action = action;
        this.data = uri;
    }

    public Intent(Context packageContext, Class<?> cls) {
        if (packageContext != null && cls != null) {
            this.component = new ComponentName(packageContext, cls);
        }
    }

    public Intent(String action, Uri uri, Context packageContext, Class<?> cls) {
        this.action = action;
        this.data = uri;
        if (packageContext != null && cls != null) {
            this.component = new ComponentName(packageContext, cls);
        }
    }

    public static Intent createChooser(Intent target, CharSequence title) {
        Intent intent = new Intent(ACTION_CHOOSER);
        intent.putExtra(EXTRA_INTENT, target);
        if (title != null) {
            intent.putExtra(EXTRA_TITLE, title.toString());
        }
        return intent;
    }

    public static Intent makeMainActivity(ComponentName mainActivity) {
        Intent intent = new Intent(ACTION_MAIN);
        intent.setComponent(mainActivity);
        intent.addCategory(CATEGORY_LAUNCHER);
        return intent;
    }

    public static Intent makeMainSelectorActivity(String selectorAction, String selectorCategory) {
        Intent intent = new Intent(ACTION_MAIN);
        intent.addCategory(CATEGORY_LAUNCHER);
        Intent selector = new Intent();
        selector.setAction(selectorAction);
        if (selectorCategory != null) {
            selector.addCategory(selectorCategory);
        }
        intent.setSelector(selector);
        return intent;
    }

    public static Intent parseUri(String uri, int flags) {
        return new Intent(ACTION_VIEW, Uri.parse(uri));
    }

    public static Intent getIntent(String uri) {
        return parseUri(uri, 0);
    }

    public static String normalizeMimeType(String type) {
        return type == null ? null : type.toLowerCase();
    }

    public String getAction() {
        return action;
    }

    public Intent setAction(String action) {
        this.action = action;
        return this;
    }

    public Uri getData() {
        return data;
    }

    public String getDataString() {
        return data == null ? null : data.toString();
    }

    public Intent setData(Uri data) {
        this.data = data;
        this.type = null;
        return this;
    }

    public String getType() {
        return type;
    }

    public Intent setType(String type) {
        this.data = null;
        this.type = type;
        return this;
    }

    public Intent setDataAndType(Uri data, String type) {
        this.data = data;
        this.type = type;
        return this;
    }

    public ComponentName getComponent() {
        return component;
    }

    public Intent setComponent(ComponentName component) {
        this.component = component;
        return this;
    }

    public Intent setClass(Context packageContext, Class<?> cls) {
        if (packageContext != null && cls != null) {
            this.component = new ComponentName(packageContext, cls);
        }
        return this;
    }

    public Intent setClassName(Context packageContext, String className) {
        if (packageContext != null) {
            this.component = new ComponentName(packageContext.getPackageName(), className);
        }
        return this;
    }

    public Intent setClassName(String packageName, String className) {
        this.component = new ComponentName(packageName, className);
        return this;
    }

    public String getPackage() {
        return packageName;
    }

    public Intent setPackage(String packageName) {
        this.packageName = packageName;
        return this;
    }

    public String getIdentifier() {
        return identifier;
    }

    public Intent setIdentifier(String identifier) {
        this.identifier = identifier;
        return this;
    }

    public int getFlags() {
        return flags;
    }

    public Intent setFlags(int flags) {
        this.flags = flags;
        return this;
    }

    public Intent addFlags(int flags) {
        this.flags |= flags;
        return this;
    }

    public Intent removeFlags(int flags) {
        this.flags &= ~flags;
        return this;
    }

    public Intent addCategory(String category) {
        if (categories == null) {
            categories = new ArrayList<String>();
        }
        if (!categories.contains(category)) {
            categories.add(category);
        }
        return this;
    }

    public void removeCategory(String category) {
        if (categories != null) {
            categories.remove(category);
        }
    }

    public boolean hasCategory(String category) {
        return categories != null && categories.contains(category);
    }

    public Set<String> getCategories() {
        if (categories == null) {
            return null;
        }
        HashSet<String> out = new HashSet<String>();
        for (int i = 0; i < categories.size(); i++) {
            out.add(categories.get(i));
        }
        return out;
    }

    public Intent putExtra(String name, boolean value) {
        extras.putBoolean(name, value);
        return this;
    }

    public Intent putExtra(String name, byte value) {
        extras.putByte(name, value);
        return this;
    }

    public Intent putExtra(String name, char value) {
        extras.putChar(name, value);
        return this;
    }

    public Intent putExtra(String name, short value) {
        extras.putShort(name, value);
        return this;
    }

    public Intent putExtra(String name, int value) {
        extras.putInt(name, value);
        return this;
    }

    public Intent putExtra(String name, long value) {
        extras.putLong(name, value);
        return this;
    }

    public Intent putExtra(String name, float value) {
        extras.putFloat(name, value);
        return this;
    }

    public Intent putExtra(String name, double value) {
        extras.putDouble(name, value);
        return this;
    }

    public Intent putExtra(String name, String value) {
        extras.putString(name, value);
        return this;
    }

    public Intent putExtra(String name, CharSequence value) {
        extras.putCharSequence(name, value);
        return this;
    }

    public Intent putExtra(String name, Bundle value) {
        extras.putBundle(name, value);
        return this;
    }

    public Intent putExtra(String name, Parcelable value) {
        extras.putParcelable(name, value);
        return this;
    }

    public Intent putExtra(String name, Parcelable[] value) {
        extras.putParcelableArray(name, value);
        return this;
    }

    public Intent putExtra(String name, Serializable value) {
        extras.putSerializable(name, value);
        return this;
    }

    public Intent putExtra(String name, Object value) {
        if (value instanceof String) {
            extras.putString(name, (String) value);
        } else if (value instanceof Integer) {
            extras.putInt(name, ((Integer) value).intValue());
        } else if (value instanceof Boolean) {
            extras.putBoolean(name, ((Boolean) value).booleanValue());
        } else if (value instanceof Long) {
            extras.putLong(name, ((Long) value).longValue());
        } else if (value instanceof Bundle) {
            extras.putBundle(name, (Bundle) value);
        } else {
            extras.put(name, value);
        }
        return this;
    }

    public Intent putExtra(String name, byte[] value) {
        extras.put(name, value);
        return this;
    }

    public Intent putExtra(String name, int[] value) {
        extras.putIntArray(name, value);
        return this;
    }

    public Intent putExtra(String name, long[] value) {
        extras.put(name, value);
        return this;
    }

    public Intent putExtra(String name, boolean[] value) {
        extras.putBooleanArray(name, value);
        return this;
    }

    public Intent putExtra(String name, char[] value) {
        extras.put(name, value);
        return this;
    }

    public Intent putExtra(String name, short[] value) {
        extras.put(name, value);
        return this;
    }

    public Intent putExtra(String name, String[] value) {
        extras.putStringArray(name, value);
        return this;
    }

    public Intent putExtra(String name, CharSequence[] value) {
        extras.put(name, value);
        return this;
    }

    public Intent putStringArrayListExtra(String name, ArrayList<String> value) {
        extras.putStringArrayList(name, value);
        return this;
    }

    public Intent putIntegerArrayListExtra(String name, ArrayList<Integer> value) {
        extras.putIntegerArrayList(name, value);
        return this;
    }

    public Intent putParcelableArrayListExtra(String name, ArrayList<? extends Parcelable> value) {
        extras.putParcelableArrayList(name, value);
        return this;
    }

    public boolean getBooleanExtra(String name, boolean defaultValue) {
        return extras.getBoolean(name, defaultValue);
    }

    public byte getByteExtra(String name, byte defaultValue) {
        return extras.getByte(name, defaultValue);
    }

    public char getCharExtra(String name, char defaultValue) {
        return extras.getChar(name, defaultValue);
    }

    public short getShortExtra(String name, short defaultValue) {
        return extras.getShort(name, defaultValue);
    }

    public int getIntExtra(String name, int defaultValue) {
        return extras.getInt(name, defaultValue);
    }

    public long getLongExtra(String name, long defaultValue) {
        return extras.getLong(name, defaultValue);
    }

    public float getFloatExtra(String name, float defaultValue) {
        return extras.getFloat(name, defaultValue);
    }

    public double getDoubleExtra(String name, double defaultValue) {
        return extras.getDouble(name, defaultValue);
    }

    public String getStringExtra(String name) {
        return extras.getString(name);
    }

    public CharSequence getCharSequenceExtra(String name) {
        return extras.getCharSequence(name);
    }

    public <T extends Parcelable> T getParcelableExtra(String name) {
        return extras.<T>getParcelable(name);
    }

    public Parcelable[] getParcelableArrayExtra(String name) {
        return extras.getParcelableArray(name);
    }

    public <T extends Parcelable> ArrayList<T> getParcelableArrayListExtra(String name) {
        return extras.<T>getParcelableArrayList(name);
    }

    public Serializable getSerializableExtra(String name) {
        return extras.<Serializable>getSerializable(name);
    }

    public ArrayList<Integer> getIntegerArrayListExtra(String name) {
        return extras.getIntegerArrayList(name);
    }

    public ArrayList<String> getStringArrayListExtra(String name) {
        return extras.getStringArrayList(name);
    }

    public Bundle getBundleExtra(String name) {
        return extras.getBundle(name);
    }

    public String[] getStringArrayExtra(String name) {
        return extras.getStringArray(name);
    }

    public CharSequence[] getCharSequenceArrayExtra(String name) {
        Object v = extras.get(name);
        return v == null ? null : (CharSequence[]) v;
    }

    public int[] getIntArrayExtra(String name) {
        return extras.getIntArray(name);
    }

    public byte[] getByteArrayExtra(String name) {
        Object v = extras.get(name);
        return v == null ? null : (byte[]) v;
    }

    public boolean[] getBooleanArrayExtra(String name) {
        return extras.getBooleanArray(name);
    }

    public long[] getLongArrayExtra(String name) {
        Object v = extras.get(name);
        return v == null ? null : (long[]) v;
    }

    public boolean hasExtra(String name) {
        return extras.containsKey(name);
    }

    public void removeExtra(String name) {
        extras.remove(name);
    }

    public Bundle getExtras() {
        return extras == null ? null : new Bundle(extras);
    }

    public Intent putExtras(Intent src) {
        if (src != null && src.extras != null) {
            extras.putAll(src.extras);
        }
        return this;
    }

    public Intent putExtras(Bundle extras) {
        if (extras != null) {
            this.extras.putAll(extras);
        }
        return this;
    }

    public Intent replaceExtras(Bundle extras) {
        this.extras = new Bundle();
        if (extras != null) {
            this.extras.putAll(extras);
        }
        return this;
    }

    public Intent replaceExtras(Intent src) {
        this.extras = new Bundle();
        if (src != null && src.extras != null) {
            this.extras.putAll(src.extras);
        }
        return this;
    }

    public Intent getSelector() {
        return selector;
    }

    public Intent setSelector(Intent selector) {
        this.selector = selector;
        return this;
    }

    public Intent cloneFilter() {
        return new Intent(this);
    }

    public Object clone() {
        return new Intent(this);
    }

    public ComponentName resolveActivity(android.content.pm.PackageManager pm) {
        if (component != null) {
            return component;
        }
        return null;
    }

    public boolean filterEquals(Intent other) {
        if (other == null) {
            return false;
        }
        if (!equal(action, other.action)) {
            return false;
        }
        if (!equal(data, other.data)) {
            return false;
        }
        if (!equal(type, other.type)) {
            return false;
        }
        if (!equal(component, other.component)) {
            return false;
        }
        if (!equal(packageName, other.packageName)) {
            return false;
        }
        Set<String> a = getCategories();
        Set<String> b = other.getCategories();
        if (a == null) {
            return b == null;
        }
        return a.equals(b);
    }

    public int filterHashCode() {
        int code = 0;
        code += action == null ? 0 : action.hashCode();
        code += data == null ? 0 : data.hashCode();
        code += type == null ? 0 : type.hashCode();
        code += component == null ? 0 : component.hashCode();
        code += packageName == null ? 0 : packageName.hashCode();
        return code;
    }

    private static boolean equal(Object a, Object b) {
        return a == null ? b == null : a.equals(b);
    }

    public String toString() {
        String s = "Intent { ";
        if (action != null) {
            s = s + "act=" + action + " ";
        }
        if (data != null) {
            s = s + "dat=" + data + " ";
        }
        if (type != null) {
            s = s + "typ=" + type + " ";
        }
        if (component != null) {
            s = s + "cmp=" + component + " ";
        }
        if (flags != 0) {
            s = s + "flg=0x" + Integer.toHexString(flags) + " ";
        }
        if (extras != null && !extras.isEmpty()) {
            s = s + "extras=" + extras.size() + " ";
        }
        return s + "}";
    }

    public android.content.ClipData getClipData() { return null; }
    public static android.content.Intent parseIntent(android.content.res.Resources p0, org.xmlpull.v1.XmlPullParser p1, android.util.AttributeSet p2) { return null; }
    public void setClipData(android.content.ClipData p0) {}
    public void setExtrasClassLoader(java.lang.ClassLoader p0) {}
    public java.lang.String toURI() { return null; }
    public void writeToParcel(android.os.Parcel p0, int p1) {}
}
