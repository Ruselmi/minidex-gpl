public class GcStress {
    static class Node {
        int value;
        Node next;
        String label;
    }

    static Node staticRoot;
    static int[] staticArray;
    static String staticText;

    public static void main(String[] args) {
        long checksum = 0;
        int rounds = 500;
        for (int r = 0; r < rounds; r++) {
            Node a = new Node();
            Node b = new Node();
            a.value = r;
            b.value = r + 1;
            a.next = b;
            b.next = a;
            a.label = "cycle-" + (r & 7);
            checksum += a.next.next.value;

            Node head = new Node();
            head.value = r & 15;
            Node cur = head;
            for (int i = 0; i < 6; i++) {
                Node n = new Node();
                n.value = i * 3 + r;
                cur.next = n;
                cur = n;
            }
            cur.next = head;
            checksum += cur.value;

            int[] arr = new int[32];
            for (int i = 0; i < arr.length; i++) {
                arr[i] = i * (r + 1);
            }
            checksum += arr[31];
            char[] chars = new char[8];
            for (int i = 0; i < chars.length; i++) {
                chars[i] = (char) (65 + ((i + r) % 26));
            }
            checksum += chars[0] + chars[7];

            String s = "tmp" + r + ":" + (r * 3);
            checksum += s.length();
            String big = "";
            for (int i = 0; i < 4; i++) {
                big = big + s;
            }
            checksum += big.length();
        }

        Node root = new Node();
        root.value = 17;
        root.label = "root-label";
        root.next = root;
        staticRoot = root;

        staticArray = new int[8];
        staticArray[0] = 3;
        staticArray[1] = 1;
        staticArray[2] = 4;
        staticArray[3] = 1;
        staticArray[4] = 5;
        staticArray[5] = 9;
        staticArray[6] = 2;
        staticArray[7] = 6;
        int sum = 0;
        for (int i = 0; i < staticArray.length; i++) {
            sum += staticArray[i];
        }

        staticText = "static" + ":" + sum;

        System.out.println("checksum=" + checksum);
        System.out.println("root=" + staticRoot.value + " " + staticRoot.next.value + " " + staticRoot.label);
        System.out.println("array=" + sum);
        System.out.println("text=" + staticText);
    }
}
