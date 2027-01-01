import android.app.ActionBar;
import android.app.Activity;
import android.app.AlertDialog;
import android.app.Application;
import android.app.Dialog;
import android.app.Service;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.DialogInterface;
import android.content.Intent;
import android.content.IntentFilter;
import android.os.Parcel;
import android.os.Parcelable;
import android.os.SystemClock;
import android.text.TextUtils;
import android.util.DisplayMetrics;
import android.view.View;
import android.view.Window;
import android.widget.ArrayAdapter;
import android.widget.BaseAdapter;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.ListView;
import android.widget.ProgressBar;
import android.widget.TextView;

public class FrameworkExpand3 {
    static String str(CharSequence cs) {
        return cs == null ? "null" : cs.toString();
    }

    static class Point implements Parcelable {
        public int describeContents() {
            return 0;
        }

        public void writeToParcel(Parcel dest, int flags) {
            dest.writeInt(7);
        }
    }

    static class MyService extends Service {
        @Override
        public void onCreate() {
            System.out.println("service-create");
        }

        @Override
        public int onStartCommand(Intent intent, int flags, int startId) {
            System.out.println("service-start:" + startId + ":" + (intent == null));
            return super.onStartCommand(intent, flags, startId);
        }
    }

    public static void main(String[] args) {
        Application app = new Application();
        app.attachBaseContext(new Context());
        app.onCreate();
        System.out.println(app.getApplicationContext() == app);
        System.out.println(app.getBaseContext() != null);
        System.out.println(app.getString(123).equals(""));
        System.out.println(app.getPackageName());

        DisplayMetrics dm = new DisplayMetrics();
        System.out.println(dm.widthPixels + "x" + dm.heightPixels);
        System.out.println((int) dm.density);
        System.out.println(dm.densityDpi);
        System.out.println((int) dm.scaledDensity);
        System.out.println((int) dm.xdpi + ":" + (int) dm.ydpi);
        DisplayMetrics dm2 = new DisplayMetrics();
        dm2.widthPixels = 800;
        dm2.heightPixels = 600;
        dm2.densityDpi = 240;
        dm2.density = 1.5f;
        dm.setTo(dm2);
        System.out.println(dm.widthPixels + "x" + dm.heightPixels + ":" + dm.densityDpi + ":" + (int) dm.density);
        dm.setToDefaults();
        System.out.println(dm.widthPixels + "x" + dm.heightPixels);

        Context ctx = new Context();
        DisplayMetrics ctxDm = ctx.getResources().getDisplayMetrics();
        System.out.println(ctxDm.widthPixels + "x" + ctxDm.heightPixels);
        System.out.println(ctx.getResources().getDisplayMetrics() == ctxDm);
        System.out.println(ctx.getString(1).equals(""));
        System.out.println(ctx.getText(1).toString().equals(""));

        SystemClock.sleep(50);
        System.out.println(SystemClock.uptimeMillis());
        System.out.println(SystemClock.elapsedRealtime());
        System.out.println(SystemClock.elapsedRealtimeNanos());
        System.out.println(SystemClock.currentThreadTimeMillis());

        Activity activity = new Activity();
        Window window = activity.getWindow();
        System.out.println(window != null);
        System.out.println(activity.getWindow() == window);
        activity.setTitle("Main");
        System.out.println(str(window.getTitle()));
        activity.requestWindowFeature(Window.FEATURE_NO_TITLE);
        System.out.println(Window.FEATURE_NO_TITLE);
        ActionBar bar = activity.getActionBar();
        System.out.println(bar == null);
        View decor = window.getDecorView();
        System.out.println(decor != null);
        System.out.println(window.getDecorView() == decor);
        View content = new View(ctx);
        content.setId(42);
        window.setContentView(content);
        System.out.println(window.getContentView() == content);
        System.out.println(window.findViewById(42) == content);
        window.setTitle("Changed");
        System.out.println(str(window.getTitle()));

        Dialog dialog = new Dialog(ctx);
        System.out.println(dialog.isShowing());
        dialog.setTitle("Hello");
        dialog.show();
        System.out.println(dialog.isShowing());
        System.out.println(dialog.isCancelable());
        dialog.setCancelable(false);
        System.out.println(dialog.isCancelable());
        dialog.hide();
        System.out.println(dialog.isShowing());
        dialog.show();
        dialog.dismiss();
        System.out.println(dialog.isShowing());
        dialog.setContentView(content);
        System.out.println(dialog.findViewById(42) == content);
        System.out.println(str(dialog.getWindow().getTitle()));

        final int[] clicks = new int[]{0, 0, 0};
        AlertDialog.Builder builder = new AlertDialog.Builder(ctx);
        builder.setTitle("Confirm");
        builder.setMessage("Proceed?");
        builder.setCancelable(true);
        builder.setPositiveButton("Yes", new DialogInterface.OnClickListener() {
            public void onClick(DialogInterface d, int which) {
                clicks[0]++;
                clicks[1] = which;
            }
        });
        builder.setNegativeButton("No", new DialogInterface.OnClickListener() {
            public void onClick(DialogInterface d, int which) {
                clicks[0]++;
                clicks[2] = which;
            }
        });
        AlertDialog alert = builder.create();
        System.out.println(alert.isShowing());
        System.out.println(str(alert.getTitle()));
        System.out.println(alert.getMessage());
        System.out.println(alert.getPositiveButtonText());
        System.out.println(alert.getNegativeButtonText());
        alert.show();
        System.out.println(alert.isShowing());
        System.out.println(alert.performPositiveClick());
        System.out.println(clicks[0] + ":" + clicks[1]);
        System.out.println(alert.performNegativeClick());
        System.out.println(clicks[0] + ":" + clicks[2]);
        alert.dismiss();
        System.out.println(alert.isShowing());
        AlertDialog shown = new AlertDialog.Builder(ctx).setTitle("Quick").setMessage("Body").show();
        System.out.println(shown.isShowing());
        System.out.println(str(shown.getTitle()));
        System.out.println(shown.getMessage());
        System.out.println(shown.performPositiveClick());
        System.out.println(DialogInterface.BUTTON_POSITIVE + ":" + DialogInterface.BUTTON_NEGATIVE);

        final int[] received = new int[]{0};
        BroadcastReceiver receiver = new BroadcastReceiver() {
            public void onReceive(Context context, Intent intent) {
                received[0]++;
                System.out.println("received:" + intent.getStringExtra("k"));
            }
        };
        System.out.println(ctx.registerReceiver(receiver, new IntentFilter("a.b.C")) == null);
        Intent intent = new Intent();
        intent.putExtra("k", "v");
        receiver.onReceive(ctx, intent);
        System.out.println(received[0]);
        ctx.unregisterReceiver(receiver);
        ctx.sendBroadcast(intent);

        IntentFilter filter = new IntentFilter("a.b.C");
        filter.addAction("d.e.F");
        filter.addAction("a.b.C");
        System.out.println(filter.countActions());
        System.out.println(filter.hasAction("a.b.C"));
        System.out.println(filter.hasAction("nope"));
        System.out.println(filter.getAction(0));
        System.out.println(filter.getAction(1));
        System.out.println(filter.getAction(5) == null);
        filter.addCategory("cat.one");
        System.out.println(filter.countCategories());
        System.out.println(filter.hasCategory("cat.one"));
        System.out.println(filter.getCategory(0));
        IntentFilter empty = new IntentFilter();
        System.out.println(empty.countActions());
        System.out.println(empty.hasAction("x"));

        Parcel parcel = Parcel.obtain();
        Point point = new Point();
        System.out.println(point.describeContents());
        point.writeToParcel(parcel, 0);
        parcel.recycle();
        parcel.writeIntArray(new int[]{1, 2});
        parcel.writeStringArray(new String[]{"a"});
        parcel.writeByteArray(new byte[]{1});
        parcel.writeParcelable(point, 0);
        System.out.println(parcel.createIntArray() == null);
        System.out.println(parcel.createStringArray() == null);
        System.out.println(parcel.createByteArray() == null);
        System.out.println(parcel.readParcelable(null) == null);

        final String[] items = new String[]{"alpha", "beta", "gamma"};
        ArrayAdapter<String> adapter = new ArrayAdapter<String>(ctx, 0, items);
        System.out.println(adapter.getCount());
        System.out.println(adapter.getItem(1));
        System.out.println(adapter.getItemId(2));
        System.out.println(adapter.getItem(9) == null);
        System.out.println(adapter.isEmpty());
        View row = adapter.getView(0, null, null);
        TextView rowText = (TextView) row;
        System.out.println(rowText.getText());
        System.out.println(adapter.getView(2, row, null) == row);
        System.out.println(rowText.getText());
        adapter.add("delta");
        System.out.println(adapter.getCount());
        System.out.println(adapter.getPosition("gamma"));
        System.out.println(adapter.getPosition("nope"));
        adapter.remove("beta");
        System.out.println(adapter.getCount());
        System.out.println(adapter.getItem(1));
        adapter.clear();
        System.out.println(adapter.getCount());
        System.out.println(adapter.isEmpty());

        BaseAdapter base = new BaseAdapter() {
            public int getCount() {
                return 3;
            }

            public Object getItem(int position) {
                return "item" + position;
            }

            public View getView(int position, View convertView, android.view.ViewGroup parent) {
                return new TextView(ctx);
            }
        };
        System.out.println(base.getCount());
        System.out.println(base.getItem(2));
        System.out.println(base.getItemId(2));
        System.out.println(base.getItemViewType(0));
        System.out.println(base.getViewTypeCount());
        System.out.println(base.hasStableIds());
        System.out.println(base.isEmpty());

        ListView list = new ListView(ctx);
        System.out.println(list.getCount());
        list.setAdapter(adapter);
        System.out.println(list.getAdapter() == adapter);
        System.out.println(list.getCount());
        System.out.println(list.getSelectedItemPosition());
        list.setSelection(1);
        System.out.println(list.getSelectedItemPosition());

        TextView tv = new TextView(ctx);
        tv.append("hello");
        tv.append(" world");
        tv.append("!?", 0, 1);
        System.out.println(tv.getText());
        System.out.println(tv.getMaxLines());
        tv.setSingleLine();
        System.out.println(tv.getMaxLines());
        tv.setSingleLine(false);
        System.out.println(tv.getMaxLines());
        tv.setMaxLines(4);
        System.out.println(tv.getMaxLines());
        tv.setTextAppearance(0);
        tv.setTextAppearance(ctx, 0);
        System.out.println(tv.getEllipsize() == null);
        tv.setEllipsize(TextUtils.TruncateAt.END);
        System.out.println(tv.getEllipsize() == TextUtils.TruncateAt.END);
        System.out.println(tv.getEllipsize().name());
        CharSequence seq = "seq";
        tv.setText(seq);
        System.out.println(tv.getText());

        ProgressBar pb = new ProgressBar(ctx);
        pb.setProgress(42);
        System.out.println(pb.getProgress());

        ImageButton ib = new ImageButton(ctx);
        ib.setImageResource(99);
        System.out.println(ib.getImageResource());
        ib.setScaleType(ImageView.CENTER_CROP);
        System.out.println(ib.getScaleType());

        MyService service = new MyService();
        service.onCreate();
        System.out.println(service.onStartCommand(null, 0, 5));
        service.stopSelf();
        service.onDestroy();
        System.out.println(Service.START_STICKY);
    }
}
