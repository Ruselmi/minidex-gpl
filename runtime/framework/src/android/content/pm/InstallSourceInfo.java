package android.content.pm;

public class InstallSourceInfo {
    private final String initiatingPackageName;
    private final String originatingPackageName;

    public InstallSourceInfo(String initiatingPackageName, String originatingPackageName) {
        this.initiatingPackageName = initiatingPackageName;
        this.originatingPackageName = originatingPackageName;
    }

    public String getInitiatingPackageName() {
        return initiatingPackageName;
    }

    public String getOriginatingPackageName() {
        return originatingPackageName;
    }

    public SigningInfo getInitiatingPackageSigningInfo() {
        return null;
    }

    public java.lang.String getInstallingPackageName() { return null; }
}
