import java.util.ArrayList;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Iterator;
import java.util.Map;
import java.util.Set;
import java.util.concurrent.atomic.AtomicBoolean;
import java.util.concurrent.atomic.AtomicInteger;
import java.util.concurrent.atomic.AtomicReference;

import org.json.JSONArray;
import org.json.JSONException;
import org.json.JSONObject;

import android.graphics.Rect;
import android.graphics.drawable.Drawable;
import android.os.Bundle;
import android.os.Parcel;

public class FrameworkExpand {
    public static void main(String[] args) throws Exception {
        AtomicReference<String> ref = new AtomicReference<String>();
        System.out.println(ref.get() == null);
        System.out.println(ref.compareAndSet(null, "one"));
        ref.set("two");
        System.out.println(ref.get());
        System.out.println(ref.getAndSet("three"));
        ref.lazySet("four");
        System.out.println(ref.get());
        System.out.println(ref.compareAndSet("three", "five"));
        System.out.println(ref.compareAndSet("four", "five"));
        System.out.println(ref.get());
        AtomicReference<String> init = new AtomicReference<String>("start");
        System.out.println(init.get());

        AtomicInteger ai = new AtomicInteger();
        System.out.println(ai.get());
        System.out.println(ai.incrementAndGet());
        System.out.println(ai.getAndIncrement());
        System.out.println(ai.get());
        System.out.println(ai.decrementAndGet());
        System.out.println(ai.addAndGet(5));
        System.out.println(ai.getAndAdd(3));
        System.out.println(ai.getAndSet(10));
        System.out.println(ai.compareAndSet(10, 20));
        System.out.println(ai.compareAndSet(10, 30));
        ai.set(7);
        System.out.println(ai.get());
        AtomicInteger ai2 = new AtomicInteger(100);
        System.out.println(ai2.getAndDecrement());
        System.out.println(ai2.get());

        AtomicBoolean ab = new AtomicBoolean();
        System.out.println(ab.get());
        System.out.println(ab.compareAndSet(false, true));
        System.out.println(ab.get());
        System.out.println(ab.getAndSet(false));
        System.out.println(ab.compareAndSet(true, true));
        System.out.println(ab.get());
        AtomicBoolean ab2 = new AtomicBoolean(true);
        System.out.println(ab2.get());

        HashSet<String> set = new HashSet<String>();
        System.out.println(set.add("alpha"));
        System.out.println(set.add("beta"));
        System.out.println(set.add("alpha"));
        System.out.println(set.size());
        System.out.println(set.contains("beta"));
        System.out.println(set.contains("gamma"));
        System.out.println(set.remove("alpha"));
        System.out.println(set.remove("alpha"));
        System.out.println(set.size());
        set.add("gamma");
        set.add("delta");
        set.add("epsilon");
        int total = 0;
        Iterator<String> it = set.iterator();
        while (it.hasNext()) {
            total += it.next().length();
        }
        System.out.println(total);
        Object[] arr = set.toArray();
        int count = 0;
        for (int i = 0; i < arr.length; i++) {
            if (set.contains(arr[i])) {
                count++;
            }
        }
        System.out.println(arr.length + ":" + count);
        ArrayList<String> probe = new ArrayList<String>();
        probe.add("beta");
        probe.add("gamma");
        System.out.println(set.containsAll(probe));
        probe.add("nope");
        System.out.println(set.containsAll(probe));
        Set<String> iface = new HashSet<String>(probe);
        System.out.println(iface.size());
        iface.clear();
        System.out.println(iface.isEmpty());

        HashMap<String, Integer> map = new HashMap<String, Integer>();
        map.put("one", 1);
        map.put("two", 2);
        map.put("three", 3);
        Set<String> keys = map.keySet();
        System.out.println(keys.size());
        System.out.println(keys.contains("two"));
        System.out.println(keys.contains("four"));
        System.out.println(keys.remove("two"));
        System.out.println(map.size());
        int sum = 0;
        int entryCount = 0;
        for (Map.Entry<String, Integer> e : map.entrySet()) {
            sum += e.getValue();
            entryCount++;
        }
        System.out.println(entryCount + ":" + sum);
        HashMap<String, Integer> single = new HashMap<String, Integer>();
        single.put("k", 10);
        Map.Entry<String, Integer> entry = single.entrySet().iterator().next();
        System.out.println(entry.getKey() + "=" + entry.getValue().intValue());
        System.out.println(entry.setValue(11).intValue());
        System.out.println(single.get("k").intValue());
        System.out.println(entry.getValue().intValue());
        System.out.println(single.entrySet().contains(entry));
        System.out.println(single.entrySet().remove(entry));
        System.out.println(single.isEmpty());

        try {
            JSONObject obj = new JSONObject();
            obj.put("name", "minidex");
            obj.put("count", 42);
            obj.put("flag", true);
            obj.put("big", 1234567890123L);
            obj.put("quote", "a\"b");
            System.out.println(obj.getString("name"));
            System.out.println(obj.getInt("count"));
            System.out.println(obj.getBoolean("flag"));
            System.out.println(obj.has("name"));
            System.out.println(obj.has("missing"));
            System.out.println(obj.optString("missing"));
            System.out.println(obj.optString("missing", "fallback"));
            System.out.println(obj.optString("name", "fallback"));
            System.out.println(obj.optInt("missing", -1));
            System.out.println(obj.optInt("count"));
            System.out.println(obj.toString());
            int keyCount = 0;
            Iterator<String> keysIt = obj.keys();
            while (keysIt.hasNext()) {
                String key = keysIt.next();
                if (obj.has(key)) {
                    keyCount++;
                }
            }
            System.out.println(keyCount);
            try {
                obj.getInt("missing");
                System.out.println("no throw");
            } catch (JSONException e) {
                System.out.println("missing-int");
            }
            JSONArray jsonArr = new JSONArray();
            jsonArr.put("a");
            jsonArr.put(7);
            jsonArr.put(obj);
            System.out.println(jsonArr.length());
            System.out.println(jsonArr.getString(0));
            System.out.println(jsonArr.getInt(1));
            System.out.println(jsonArr.getJSONObject(2).getString("name"));
            System.out.println(jsonArr.toString());
        } catch (JSONException e) {
            System.out.println("unexpected-json-error");
        }

        Bundle bundle = new Bundle();
        bundle.putString("s", "hello");
        bundle.putInt("i", 42);
        bundle.putLong("l", 9876543210L);
        bundle.putBoolean("b", true);
        bundle.putStringArray("arr", new String[] {"x", "y"});
        System.out.println(bundle.getString("s"));
        System.out.println(bundle.getInt("i"));
        System.out.println(bundle.getInt("missing", -5));
        System.out.println(bundle.getLong("l"));
        System.out.println(bundle.getBoolean("b"));
        System.out.println(bundle.getBoolean("missing"));
        String[] arr2 = bundle.getStringArray("arr");
        System.out.println(arr2.length + ":" + arr2[0] + arr2[1]);
        System.out.println(bundle.containsKey("i"));
        System.out.println(bundle.containsKey("nope"));
        System.out.println(bundle.size());
        System.out.println(bundle.isEmpty());
        bundle.putInt("i", 43);
        System.out.println(bundle.getInt("i"));
        bundle.remove("i");
        System.out.println(bundle.containsKey("i"));
        System.out.println(bundle.size());

        Rect rect = new Rect(1, 2, 30, 40);
        System.out.println(rect.left + "," + rect.top + "," + rect.right + "," + rect.bottom);
        System.out.println(rect.width() + "x" + rect.height());
        rect.set(5, 6, 15, 26);
        System.out.println(rect.left + "," + rect.top + "," + rect.right + "," + rect.bottom);
        System.out.println(rect.width() + "x" + rect.height());
        System.out.println(rect.contains(10, 10));
        System.out.println(rect.contains(20, 10));
        Rect copy = new Rect(rect);
        copy.offset(1, 1);
        System.out.println(copy.left + "," + copy.top + "," + copy.right + "," + copy.bottom);
        System.out.println(rect.equals(new Rect(5, 6, 15, 26)));
        System.out.println(rect.toString());

        Parcel parcel = Parcel.obtain();
        parcel.writeInt(5);
        parcel.writeString("ignored");
        System.out.println(parcel.readInt());
        System.out.println(parcel.readString() == null);
        parcel.setDataPosition(7);
        System.out.println(parcel.dataPosition());
        parcel.recycle();

        Drawable drawable = new Drawable();
        drawable.setBounds(1, 2, 11, 22);
        Rect bounds = drawable.getBounds();
        System.out.println(bounds.width() + "x" + bounds.height());
        drawable.setAlpha(128);
        System.out.println(drawable.getAlpha());
        System.out.println(drawable.isVisible());
        drawable.setVisible(false, true);
        System.out.println(drawable.isVisible());
        System.out.println(drawable.getIntrinsicWidth());
        System.out.println(drawable.mutate().getAlpha());
    }
}
