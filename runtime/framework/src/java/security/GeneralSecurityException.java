package java.security;

public class GeneralSecurityException extends Exception {
    public GeneralSecurityException() {
        super();
    }

    public GeneralSecurityException(String message) {
        super(message);
    }

    public GeneralSecurityException(Throwable cause) {
        super(cause == null ? null : String.valueOf(cause));
    }

    public GeneralSecurityException(java.lang.String p0, java.lang.Throwable p1) {}
}
