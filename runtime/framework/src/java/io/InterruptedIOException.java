package java.io;

public class InterruptedIOException extends IOException {
    private String detailMessage;
    public InterruptedIOException() {
    }

    public String getMessage() {
        String m = detailMessage;
        if (m != null) {
            return m;
        }
        return super.getMessage();
    }
}
