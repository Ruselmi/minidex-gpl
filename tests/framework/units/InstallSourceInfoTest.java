import android.content.pm.InstallSourceInfo;

/** A package's installer is both its installing and its initiating app. */
public class InstallSourceInfoTest {
    public static void main(String[] args) {
        for (String installer : new String[] {"com.example.store", null}) {
            InstallSourceInfo info = InstallSourceInfo.of(installer);
            if (!java.util.Objects.equals(info.getInstallingPackageName(), installer)
                    || !java.util.Objects.equals(info.getInitiatingPackageName(), installer)) {
                throw new AssertionError(installer);
            }
        }
        System.out.println("InstallSourceInfoTest ok");
    }
}
