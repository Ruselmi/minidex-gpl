import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collection;
import java.util.HashMap;
import java.util.Iterator;
import java.util.LinkedHashMap;
import java.util.List;
import java.util.Map;
import java.util.TreeMap;
import java.util.function.BiConsumer;
import java.util.function.BiFunction;
import java.util.function.Function;

public class FrameworkExpand8 {
    static String sorted(Object[] a) {
        String[] s = new String[a.length];
        for (int i = 0; i < a.length; i++) {
            s[i] = String.valueOf(a[i]);
        }
        for (int i = 1; i < s.length; i++) {
            String key = s[i];
            int j = i - 1;
            while (j >= 0 && s[j].compareTo(key) > 0) {
                s[j + 1] = s[j];
                j--;
            }
            s[j + 1] = key;
        }
        return Arrays.toString((Object[]) s);
    }

    static void pi(Integer v) {
        if (v == null) {
            System.out.println("null");
        } else {
            System.out.println(v.intValue());
        }
    }

    public static void main(String[] args) {
        HashMap<String, String> views = new HashMap<String, String>();
        views.put("a", "one");
        views.put("b", "two");
        views.put("c", "three");

        Collection<String> vs = views.values();
        System.out.println(vs.size());
        System.out.println(vs.contains("two"));
        System.out.println(vs.contains("nine"));
        System.out.println(vs.isEmpty());
        String joined = "";
        for (String v : views.values()) {
            joined = joined + v + ",";
        }
        System.out.println(sorted(joined.split(",")));
        System.out.println(sorted(views.keySet().toArray()));
        System.out.println(sorted(views.values().toArray()));
        System.out.println(views.entrySet().size());
        System.out.println(views.entrySet().contains(views.entrySet().iterator().next()));
        System.out.println(views.keySet().containsAll(new ArrayList<String>(Arrays.asList("a", "b", "c"))));

        System.out.println(vs.remove("two"));
        System.out.println(views.size());
        System.out.println(views.containsKey("b"));

        views.put("b", "two");
        Iterator<String> vit = views.values().iterator();
        while (vit.hasNext()) {
            String v = vit.next();
            if (v.equals("one")) {
                vit.remove();
            }
        }
        System.out.println(views.size());
        System.out.println(views.containsKey("a"));

        views.put("a", "one");
        Iterator<Map.Entry<String, String>> eit = views.entrySet().iterator();
        System.out.println(eit.hasNext());
        Map.Entry<String, String> first = eit.next();
        String old = first.setValue("changed");
        System.out.println(old);
        System.out.println(views.get(first.getKey()));

        try {
            views.values().add("nope");
            System.out.println("added");
        } catch (UnsupportedOperationException e) {
            System.out.println("uoe");
        }

        vs.clear();
        System.out.println(views.size());
        System.out.println(vs.isEmpty());

        HashMap<String, String> sone = new HashMap<String, String>();
        sone.put("k", "v");
        System.out.println(sone.toString());
        HashMap<String, String> scopy = new HashMap<String, String>();
        scopy.putAll(sone);
        System.out.println(scopy.equals(sone));
        System.out.println(scopy.hashCode() == sone.hashCode());

        HashMap<String, Integer> m = new HashMap<String, Integer>();
        m.put("x", 10);
        m.put("y", 20);
        m.put("z", 30);
        pi(m.getOrDefault("x", -1));
        pi(m.getOrDefault("nope", -1));
        System.out.println(m.getOrDefault("nope", (Integer) null) == null);
        pi(m.putIfAbsent("x", 99));
        pi(m.putIfAbsent("w", 40));
        pi(m.get("x"));
        pi(m.get("w"));

        System.out.println(m.remove("y", 21));
        System.out.println(m.remove("y", 20));
        System.out.println(m.containsKey("y"));
        System.out.println(m.remove("nope", null));

        pi(m.replace("x", 11));
        pi(m.get("x"));
        pi(m.replace("nope", 5));
        System.out.println(m.replace("x", 11, 12));
        System.out.println(m.replace("x", 11, 13));
        pi(m.get("x"));

        Function<String, Integer> half = new Function<String, Integer>() {
            public Integer apply(String s) {
                return Integer.valueOf(s.length() * 5);
            }
        };
        pi(m.computeIfAbsent("x", half));
        pi(m.computeIfAbsent("long", half));
        pi(m.get("long"));

        BiFunction<String, Integer, Integer> inc = new BiFunction<String, Integer, Integer>() {
            public Integer apply(String s, Integer v) {
                return v == null ? null : Integer.valueOf(v.intValue() + 1);
            }
        };
        pi(m.computeIfPresent("x", inc));
        pi(m.get("x"));
        pi(m.computeIfPresent("nope", inc));
        pi(m.compute("z", inc));
        pi(m.compute("gone", inc));
        System.out.println(m.containsKey("gone"));

        BiFunction<Integer, Integer, Integer> add = new BiFunction<Integer, Integer, Integer>() {
            public Integer apply(Integer a, Integer b) {
                return Integer.valueOf(a.intValue() + b.intValue());
            }
        };
        pi(m.merge("long", 7, add));
        pi(m.merge("fresh", 8, add));
        pi(m.get("fresh"));

        final int[] acc = new int[1];
        m.forEach(new BiConsumer<String, Integer>() {
            public void accept(String k, Integer v) {
                acc[0] += v.intValue();
            }
        });
        System.out.println(acc[0]);

        m.replaceAll(new BiFunction<String, Integer, Integer>() {
            public Integer apply(String k, Integer v) {
                return Integer.valueOf(v.intValue() + 1);
            }
        });
        pi(m.get("x"));
        pi(m.get("w"));

        LinkedHashMap<String, String> lm = new LinkedHashMap<String, String>();
        lm.put("a", "1");
        lm.put("b", "2");
        System.out.println(lm.values().size());
        System.out.println(lm.getOrDefault("b", "0"));
        System.out.println(lm.putIfAbsent("a", "5"));
        System.out.println(lm.values().remove("1"));
        System.out.println(lm.containsKey("a"));

        TreeMap<String, String> tm = new TreeMap<String, String>();
        tm.put("c", "3");
        tm.put("a", "1");
        tm.put("b", "2");
        tm.put("a", "10");
        System.out.println(tm.size());
        System.out.println(tm.get("a"));
        System.out.println(tm.firstKey());
        System.out.println(tm.lastKey());
        System.out.println(sorted(tm.keySet().toArray()));
        System.out.println(sorted(tm.values().toArray()));
        List<String> order = new ArrayList<String>();
        for (Map.Entry<String, String> e : tm.entrySet()) {
            order.add(e.getKey() + "=" + e.getValue());
        }
        System.out.println(order.toString());
        System.out.println(tm.containsKey("b"));
        System.out.println(tm.remove("b"));
        System.out.println(tm.size());
        System.out.println(tm.getOrDefault("zz", "-1"));
        System.out.println(tm.computeIfAbsent("d", new Function<String, String>() {
            public String apply(String s) {
                return "4";
            }
        }));
        System.out.println(sorted(tm.keySet().toArray()));

        Map<String, Integer> iface = m;
        pi(iface.getOrDefault("missing", Integer.valueOf(42)));
        System.out.println(iface.values().contains(Integer.valueOf(13)));
        System.out.println("done");
    }
}
