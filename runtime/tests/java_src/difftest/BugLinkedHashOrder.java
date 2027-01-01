import java.util.LinkedHashMap;
import java.util.Map;

public class BugLinkedHashOrder {
    public static void main(String[] args) {
        Map<String, Integer> ordered = new LinkedHashMap<>();
        ordered.put("b", 2);
        ordered.put("a", 1);
        ordered.put("c", 3);
        String order = "";
        for (String key : ordered.keySet()) {
            order += key;
        }
        System.out.println(order);
    }
}
