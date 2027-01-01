package java.util;

public class ServiceConfigurationError extends Error {
    private String detailMessage;
    private Throwable cause;
    public ServiceConfigurationError(String message, Throwable cause) {
        this.detailMessage = message;
        this.cause = cause;
    }

    public String getMessage() {
        String m = detailMessage;
        if (m != null) {
            return m;
        }
        return super.getMessage();
    }
}
