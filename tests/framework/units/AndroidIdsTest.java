import android.os.Process;

/** Process.getUidForName/getGidForName: Android's fixed ids, not the host's. */
public class AndroidIdsTest {
    static void eq(int want, String name) {
        int uid = Process.getUidForName(name);
        int gid = Process.getGidForName(name);
        if (uid != want || gid != want) {
            throw new AssertionError(name + ": want " + want + ", got " + uid + " " + gid);
        }
    }

    public static void main(String[] args) {
        eq(0, "root");
        eq(1000, "system");
        eq(2000, "shell");
        eq(3003, "inet");
        eq(1023, "media_rw");
        eq(10123, "u0_a123");
        eq(1001000, "u10_system");
        eq(1234, "1234");
        eq(-1, "wheel");
        eq(-1, "");
        System.out.println("ok android ids");
    }
}
