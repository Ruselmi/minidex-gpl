package android.content.pm;

public class SigningInfo {
    public SigningInfo() {}

    public boolean hasMultipleSigners() {
        return false;
    }

    public boolean hasPastSigningCertificates() {
        return false;
    }

    public Signature[] getSigningCertificateHistory() {
        return new Signature[0];
    }

    public Signature[] getApkContentsSigners() {
        return new Signature[0];
    }
}
