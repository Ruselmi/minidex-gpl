import java.util.ArrayList;
import java.util.Collections;
import java.util.Comparator;
import java.util.HashMap;
import java.util.HashSet;
import java.util.Iterator;
import java.util.List;
import java.util.Map;
import java.util.Set;

public class CollectionsCase {
    public static void main(String[] args) {
        List<Integer> list = new ArrayList<>();
        for (int i = 0; i < 10; i++) list.add(i * i);
        int first = list.get(0);
        int ninth = list.get(9);
        System.out.println(list.size() + ":" + first + "," + ninth);
        list.remove(Integer.valueOf(16));
        System.out.println(list.contains(16) + ":" + list.indexOf(49));
        Collections.sort(list, new Comparator<Integer>() {
            public int compare(Integer a, Integer b) {
                return b - a;
            }
        });
        int lo = list.get(0);
        int hi = list.get(1);
        int last = list.get(list.size() - 1);
        System.out.println(lo + "," + hi + "," + last);
        Collections.sort(list);
        int sm = list.get(0);
        int lg = list.get(list.size() - 1);
        System.out.println(sm + "," + lg);
        int sum = 0;
        for (int v : list) sum += v;
        System.out.println(sum);

        Set<String> set = new HashSet<>();
        set.add("a");
        set.add("b");
        set.add("a");
        System.out.println(set.size() + ":" + set.contains("b") + ":" + set.contains("z"));
        set.remove("a");
        System.out.println(set.size() + ":" + set.contains("a"));

        Map<String, Integer> map = new HashMap<>();
        String[] keys = {"one", "two", "three", "two", "four"};
        for (int i = 0; i < keys.length; i++) {
            Integer prev = map.get(keys[i]);
            map.put(keys[i], prev == null ? 1 : prev + 1);
        }
        System.out.println(map.size());
        int two = map.get("two");
        int three = map.get("three");
        System.out.println(two + ":" + three + ":" + (map.get("zzz") == null));
        System.out.println(map.containsKey("four") + ":" + map.containsValue(2));
        map.remove("one");
        System.out.println(map.size() + ":" + map.containsKey("one"));

        List<String> names = new ArrayList<>();
        names.add("carol");
        names.add("alice");
        names.add("bob");
        Collections.sort(names);
        String joined = "";
        Iterator<String> it = names.iterator();
        while (it.hasNext()) joined += it.next() + "/";
        System.out.println(joined);
        names.clear();
        System.out.println(names.isEmpty() + ":" + names.size());

        try {
            list.get(100);
            System.out.println("no-oob");
        } catch (IndexOutOfBoundsException e) {
            System.out.println("ioobe");
        }
        map.put("nilkey", 5);
        Integer nil = map.get("nilkey");
        System.out.println(nil.intValue());
    }
}
