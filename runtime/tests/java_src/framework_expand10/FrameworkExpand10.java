import android.content.ContentValues;
import android.content.res.ColorStateList;
import android.database.Cursor;
import android.database.sqlite.SQLiteCursor;
import android.database.sqlite.SQLiteDatabase;
import android.database.sqlite.SQLiteStatement;
import android.location.Location;
import android.net.ConnectivityManager;
import android.net.NetworkInfo;
import android.os.ServiceManager;
import android.os.StatFs;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.telephony.TelephonyManager;
import android.text.Html;
import android.util.Base64;
import android.util.JsonReader;
import android.util.JsonToken;
import android.view.WindowManager;
import android.view.WindowManagerImpl;

import java.io.StringReader;

public class FrameworkExpand10 {
    public static void main(String[] args) throws Exception {
        json();
        database();
        base64AndColors();
        services();
        locationAndTelephony();
        network();
        html();
        statfs();
        windowManager();
    }

    static void json() throws Exception {
        String src = "{\"name\":\"alpha\",\"num\":42,\"big\":3000000000,"
                + "\"dbl\":1.5,\"bool\":true,\"nil\":null,"
                + "\"arr\":[1,\"two\",{\"x\":9}],"
                + "\"obj\":{\"k\":\"v\",\"n\":-7}}";
        JsonReader r = new JsonReader(new StringReader(src));
        System.out.println(r.peek() != null ? r.peek().toString() : "NULL");
        r.beginObject();
        System.out.println(r.hasNext());
        while (r.hasNext()) {
            String name = r.nextName();
            if (name.equals("name")) {
                System.out.println(name + "=" + r.nextString());
            } else if (name.equals("num")) {
                System.out.println(name + "=" + r.nextInt());
            } else if (name.equals("big")) {
                System.out.println(name + "=" + r.nextLong());
            } else if (name.equals("dbl")) {
                System.out.println(name + "=" + r.nextDouble());
            } else if (name.equals("bool")) {
                System.out.println(name + "=" + r.nextBoolean());
            } else if (name.equals("nil")) {
                r.skipValue();
                System.out.println(name + "=skipped");
            } else if (name.equals("arr")) {
                r.beginArray();
                System.out.println("arr[" + r.nextInt() + "," + r.nextString() + "]");
                r.skipValue();
                r.endArray();
            } else if (name.equals("obj")) {
                r.beginObject();
                System.out.println("obj:" + r.nextName() + "=" + r.nextString());
                System.out.println("obj:" + r.nextName() + "=" + r.nextInt());
                r.endObject();
            }
        }
        r.endObject();
        System.out.println(r.peek() != null ? r.peek().toString() : "NULL");
        r.close();
        System.out.println(r.peek() != null ? r.peek().toString() : "NULL");
        JsonToken[] tokens = JsonToken.values();
        System.out.println(tokens.length + ":" + tokens[0].toString() + ":" + tokens[tokens.length - 1].toString());
    }

    static void database() {
        SQLiteDatabase db = SQLiteDatabase.openOrCreateDatabase("/data/t.db", null);
        System.out.println(db.getPath());
        System.out.println(db.isOpen());
        db.execSQL("CREATE TABLE t(a)");
        db.beginTransaction();
        System.out.println(db.inTransaction());
        ContentValues cv = new ContentValues();
        cv.put("a", 1);
        System.out.println(db.insert("t", null, cv));
        db.setTransactionSuccessful();
        db.endTransaction();
        System.out.println(db.inTransaction());
        System.out.println(db.rawQuery("SELECT * FROM t", null) == null);
        System.out.println(db.update("t", cv, null, null));
        System.out.println(db.delete("t", null, null));
        SQLiteStatement st = db.compileStatement("SELECT count(*) FROM t");
        st.bindLong(1, 5);
        st.execute();
        System.out.println(st.simpleQueryForLong());
        System.out.println(st.executeInsert());
        System.out.println(st.executeUpdateDelete());
        db.close();
        System.out.println(db.isOpen());
        SQLiteCursor cursor = new SQLiteCursor(null, "t", null);
        Cursor c = cursor;
        System.out.println(c.getCount() + ":" + c.requery() + ":" + (c.getExtras() != null));
        System.out.println(c.getColumnIndex("a") + ":" + c.getColumnCount() + ":" + c.isClosed());
    }

    static void base64AndColors() {
        byte[] data = new byte[] { 1, 2, 3, 4, 5 };
        String enc = Base64.encodeToString(data, Base64.NO_WRAP);
        System.out.println(enc);
        byte[] dec = Base64.decode(enc, Base64.NO_WRAP);
        System.out.println(dec.length + ":" + dec[0] + ":" + dec[4]);
        System.out.println(Base64.encodeToString(data, Base64.URL_SAFE | Base64.NO_PADDING));
        ColorStateList csl = ColorStateList.valueOf(0xff112233);
        System.out.println(csl.getDefaultColor());
        System.out.println(csl.isStateful());
        System.out.println(Integer.toHexString(csl.withAlpha(128).getDefaultColor()));
    }

    static void services() {
        System.out.println(ServiceManager.getService("activity") == null);
        System.out.println(ServiceManager.listServices().length);
        android.app.ActivityManager am = new android.app.ActivityManager();
        System.out.println(am.getMemoryClass());
        System.out.println(am.isLowRamDevice());
        android.app.ActivityManager.MemoryInfo mi = new android.app.ActivityManager.MemoryInfo();
        am.getMemoryInfo(mi);
        System.out.println(mi.totalMem + ":" + mi.availMem + ":" + mi.lowMemory);
        android.app.ActivityManager.RunningAppProcessInfo rap =
                new android.app.ActivityManager.RunningAppProcessInfo();
        android.app.ActivityManager.getMyMemoryState(rap);
        System.out.println(rap.processName + ":" + rap.pid + ":" + rap.importance);
        System.out.println(am.getRunningAppProcesses().size());
        System.out.println(am.getRunningTasks(1).size());
        System.out.println(am.getHistoricalProcessExitReasons("x", 0, 1).size());
        Vibrator v = new Vibrator();
        System.out.println(v.hasVibrator());
        v.vibrate(10L);
        v.vibrate(VibrationEffect.createOneShot(20L, VibrationEffect.DEFAULT_AMPLITUDE));
        v.cancel();
        System.out.println(VibrationEffect.createOneShot(20L, 5).getDuration());
        System.out.println(new android.os.VibratorManager().getDefaultVibrator().hasVibrator());
    }

    static void locationAndTelephony() {
        Location loc = new Location("gps");
        loc.setLatitude(12.5);
        loc.setLongitude(-7.25);
        loc.setAccuracy(3.5f);
        loc.setTime(1000L);
        System.out.println(loc.getLatitude());
        System.out.println(loc.getLongitude());
        System.out.println(loc.getAccuracy());
        System.out.println(loc.getTime());
        System.out.println(loc.toString());
        TelephonyManager tm = new TelephonyManager();
        System.out.println(tm.getPhoneCount());
        System.out.println(tm.getNetworkType());
        System.out.println(tm.getPhoneType());
        System.out.println("[" + tm.getNetworkOperator() + "]");
        System.out.println("[" + tm.getSimOperator() + "]");
        System.out.println(tm.getImei(0) == null);
        System.out.println(tm.isDataEnabled());
        System.out.println(new android.telephony.TelephonyDisplayInfo(13, 1).getOverrideNetworkType());
    }

    static void network() {
        ConnectivityManager cm = new ConnectivityManager();
        NetworkInfo ni = cm.getActiveNetworkInfo();
        System.out.println(ni.isConnected());
        System.out.println(ni.isConnectedOrConnecting());
        System.out.println(ni.getType());
        System.out.println(ni.getSubtype());
        System.out.println(ni.getDetailedState().toString());
        System.out.println(ni.isRoaming());
        System.out.println(cm.getActiveNetwork() == null);
        System.out.println(cm.getNetworkCapabilities(null) == null);
        System.out.println(cm.isActiveNetworkMetered());
        cm.registerDefaultNetworkCallback(new ConnectivityManager.NetworkCallback() {});
        android.net.NetworkRequest req = new android.net.NetworkRequest.Builder()
                .addCapability(ConnectivityManager.NET_CAPABILITY_INTERNET)
                .addTransportType(ConnectivityManager.TRANSPORT_WIFI)
                .build();
        System.out.println(req.getCapabilities().length + ":" + req.getTransports().length);
        System.out.println(new android.net.Network(3).toString());
    }

    static void html() {
        CharSequence spanned = Html.fromHtml("<b>Hi</b> &amp; bye &lt;3");
        System.out.println(spanned.toString());
        System.out.println(spanned.length());
        System.out.println(spanned.charAt(0));
        System.out.println(Html.fromHtml("<i>abc</i>").subSequence(0, 2).toString());
        System.out.println(Html.escapeHtml("<a>&</a>"));
    }

    static void statfs() {
        StatFs sf = new StatFs("/data");
        System.out.println(sf.getBlockSizeLong());
        System.out.println(sf.getBlockCountLong());
        System.out.println(sf.getAvailableBlocksLong());
        System.out.println(sf.getAvailableBytes());
        System.out.println(sf.getTotalBytes());
        System.out.println(sf.getBlockCount());
        System.out.println(sf.getAvailableBlocks());
    }

    static void windowManager() {
        WindowManager wm = new WindowManagerImpl();
        System.out.println(wm.getCurrentWindowMetrics().getBounds().width());
        System.out.println(wm.getMaximumWindowMetrics().getBounds().height());
        System.out.println(wm.getDefaultDisplay().getWidth());
    }
}
