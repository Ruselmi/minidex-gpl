import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashMap;
import java.util.Iterator;
import java.util.LinkedList;
import java.util.List;
import java.util.Map;

public class JarUtilDemo {
    public static void main(String[] args) {
        List<String> a = new ArrayList<String>();
        System.out.println(a.isEmpty());
        a.add("alpha");
        a.add("beta");
        a.add("gamma");
        a.add(1, "inserted");
        System.out.println(a.size());
        System.out.println(a.get(0) + "," + a.get(1) + "," + a.get(3));
        System.out.println(a.set(2, "BETA"));
        System.out.println(a.get(2));
        System.out.println(a.remove(1));
        System.out.println(a.size());
        System.out.println(a.contains("beta"));
        System.out.println(a.contains("BETA"));
        System.out.println(a.indexOf("gamma"));
        System.out.println(a.indexOf("nope"));
        for (int i = 0; i < 20; i++) {
            a.add("v" + i);
        }
        System.out.println(a.size());
        a.remove("v19");
        System.out.println(a.size() + ":" + a.get(a.size() - 1));
        Object[] arr = a.toArray();
        System.out.println(arr.length);
        System.out.println(arr[0] + "," + arr[1]);

        Iterator<String> it = a.iterator();
        int n = 0;
        String last = "";
        while (it.hasNext()) {
            last = it.next();
            n++;
        }
        System.out.println(n + ":" + last);
        a.clear();
        System.out.println(a.isEmpty() + ":" + a.size());

        LinkedList<String> linked = new LinkedList<String>();
        linked.add("one");
        linked.add("two");
        linked.add(0, "zero");
        linked.add("three");
        System.out.println(linked.size() + ":" + linked.get(0) + "," + linked.get(2));
        System.out.println(linked.remove(1));
        System.out.println(linked.set(0, "ZERO"));
        System.out.println(linked.contains("three") + ":" + linked.indexOf("three"));
        Iterator<String> lit = linked.iterator();
        String joined = "";
        while (lit.hasNext()) {
            joined = joined + lit.next() + " ";
        }
        System.out.println(joined);
        linked.clear();
        System.out.println(linked.isEmpty());

        HashMap<String, Integer> map = new HashMap<String, Integer>();
        System.out.println(map.isEmpty());
        map.put("a", 1);
        map.put("b", 2);
        map.put("c", 3);
        int prev = map.put("b", 20);
        System.out.println(prev);
        System.out.println(map.size());
        int bval = map.get("b");
        System.out.println(bval);
        System.out.println(map.containsKey("c"));
        System.out.println(map.containsKey("zzz"));
        System.out.println(map.containsValue(3));
        System.out.println(map.containsValue(99));
        int removed = map.remove("a");
        System.out.println(removed);
        System.out.println(map.size());
        for (int i = 0; i < 40; i++) {
            map.put("k" + i, i);
        }
        System.out.println(map.size());
        int k0 = map.get("k0");
        int k39 = map.get("k39");
        System.out.println(k0 + "," + k39);
        int k20 = map.remove("k20");
        System.out.println(k20);
        int count = 0;
        int sum = 0;
        for (int i = 0; i < 40; i++) {
            if (i != 20) {
                int v = map.get("k" + i);
                sum += v;
                count++;
            }
        }
        System.out.println(count + ":" + sum);
        map.clear();
        System.out.println(map.isEmpty());

        List<String> empty = Collections.emptyList();
        System.out.println(empty.size());
        List<String> col = new ArrayList<String>();
        System.out.println(Collections.addAll(col, "x", "y", "z"));
        System.out.println(col.size() + ":" + col.get(1));

        int[] nums = new int[] {5, 3, 9, 1, 3};
        System.out.println(Arrays.toString(nums));
        Arrays.sort(nums);
        System.out.println(Arrays.toString(nums));
        Arrays.fill(nums, 2, 4, 7);
        System.out.println(Arrays.toString(nums));
        Arrays.fill(nums, 8);
        System.out.println(Arrays.toString(nums));
        String[] words = new String[] {"a", "b"};
        System.out.println(Arrays.toString(words));
        System.out.println(Arrays.toString(new int[0]));
        System.out.println(Arrays.toString((Object[]) null));
    }
}
