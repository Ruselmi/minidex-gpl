import android.provider.Settings;

/** The settings that open a device up read off where unset, with no default given. */
public class SecuritySettingsTest {
    public static void main(String[] args) throws Exception {
        for (String name : new String[] {Settings.Global.ADB_ENABLED,
                Settings.Global.DEVELOPMENT_SETTINGS_ENABLED,
                Settings.Secure.ALLOW_MOCK_LOCATION, Settings.Secure.INSTALL_NON_MARKET_APPS}) {
            check(name, "0".equals(Settings.Global.getString(null, name)));
            check(name, "0".equals(Settings.Secure.getString(null, name)));
            check(name, Settings.Global.getInt(null, name) == 0);
            check(name, Settings.Secure.getInt(null, name) == 0);
            check(name, Settings.Global.getInt(null, name, 1) == 0);
        }
        // Another unset setting stays unset.
        check("unset", Settings.Global.getString(null, "example_unset") == null);
        try {
            Settings.Global.getInt(null, "example_unset");
            check("unset getInt", false);
        } catch (Settings.SettingNotFoundException expected) {
        }
        System.out.println("SecuritySettingsTest ok");
    }

    private static void check(String what, boolean ok) {
        if (!ok) {
            throw new AssertionError(what);
        }
    }
}
