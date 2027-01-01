package android.content.pm;

public class FeatureInfo {
    public static final int GL_ES_VERSION_UNDEFINED = 0;
    public static final int FLAG_REQUIRED = 0x0001;

    public String name;
    public int reqGlEsVersion;
    public int flags;
    public int version;

    public FeatureInfo() {}
}
