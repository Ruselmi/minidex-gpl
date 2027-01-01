package java.lang;

public class UnsupportedClassVersionError extends Error {
    private String detailMessage;
    public UnsupportedClassVersionError(String message) {
        this.detailMessage = message;
    }

    public String getMessage() {
        String m = detailMessage;
        if (m != null) {
            return m;
        }
        return super.getMessage();
    }
}
