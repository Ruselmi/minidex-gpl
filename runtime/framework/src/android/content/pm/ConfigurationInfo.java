package android.content.pm;

public class ConfigurationInfo {
    public int reqGlEsVersion;
    public int reqInputFeatures;
    public int reqKeyboardType;
    public int reqNavigation;
    public int reqTouchScreen;

    public ConfigurationInfo() {}

    public String getGlEsVersion() {
        return "3.2";
    }
}
