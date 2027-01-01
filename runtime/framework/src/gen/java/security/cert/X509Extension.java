package java.security.cert;

public interface X509Extension {
    default java.util.Set getCriticalExtensionOIDs() { return null; }
    default byte[] getExtensionValue(java.lang.String p0) { return null; }
    default java.util.Set getNonCriticalExtensionOIDs() { return null; }
    default boolean hasUnsupportedCriticalExtension() { return false; }
}
