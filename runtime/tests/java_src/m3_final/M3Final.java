import android.app.Activity;
import android.app.Service;
import android.content.Context;
import android.content.Intent;
import android.view.LayoutInflater;
import android.view.View;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

import java.lang.reflect.Method;
import java.util.ArrayList;
import java.util.Collections;
import java.util.HashMap;
import java.util.LinkedHashSet;
import java.util.regex.Matcher;
import java.util.regex.Pattern;

public class M3Final {
    static final int RES_STRING = 0x7f010000;
    static final int LAYOUT = 0x7f020000;
    static final int ID_LABEL = 0x7f030001;
    static final int ID_BUTTON = 0x7f030002;

    static class DemoSvc extends Service {
        @Override
        public int onStartCommand(Intent intent, int flags, int startId) {
            return START_STICKY;
        }
    }

    public String greet(String name) {
        return "hi " + name;
    }

    public static void main(String[] args) throws Exception {
        Activity a = new Activity();
        System.out.println("res=[" + a.getString(RES_STRING) + "]");

        LayoutInflater li = LayoutInflater.from(a);
        FrameLayout parent = new FrameLayout(a);
        View root = li.inflate(LAYOUT, parent, false);
        System.out.println("inflate=" + (root instanceof LinearLayout) + " child=" + parent.getChildCount());
        TextView label = (TextView) root.findViewById(ID_LABEL);
        Button button = (Button) root.findViewById(ID_BUTTON);
        System.out.println("view=" + (label != null ? label.getText() : "none")
                + "/" + (button != null ? button.getText() : "none"));

        Pattern p = Pattern.compile("(\\w+)-(\\d+)");
        Matcher m = p.matcher("abc-123");
        System.out.println("regex=" + m.matches() + ":" + m.group(1) + ":" + m.group(2));

        ArrayList<String> list = new ArrayList<String>();
        list.add("c");
        list.add("a");
        list.add("b");
        Collections.sort(list);
        HashMap<String, Integer> map = new HashMap<String, Integer>();
        map.put("k", 7);
        LinkedHashSet<String> set = new LinkedHashSet<String>();
        set.add("y");
        set.add("x");
        set.add("y");
        System.out.println("col=" + list + ":" + map.get("k") + ":" + set);

        M3Final self = new M3Final();
        Method gm = M3Final.class.getMethod("greet", String.class);
        System.out.println("refl=" + (String) gm.invoke(self, "vm"));

        DemoSvc svc = new DemoSvc();
        Object service = a.getSystemService(Context.LAYOUT_INFLATER_SERVICE);
        System.out.println("svc=" + svc.onStartCommand(null, 0, 1) + ":" + Service.START_NOT_STICKY
                + ":" + (service instanceof LayoutInflater));

        Object dex = new dalvik.system.DexClassLoader("d", "o", null, null);
        Object path = new dalvik.system.PathClassLoader("p", null);
        Object dlcl = new dalvik.system.DelegateLastClassLoader("q", null);
        System.out.println("cl=" + (dex != null) + ":" + (path != null) + ":" + (dlcl != null));
    }
}
