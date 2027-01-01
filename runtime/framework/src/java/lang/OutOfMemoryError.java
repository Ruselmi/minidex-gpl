package java.lang;

public class OutOfMemoryError extends Error {
    private String detailMessage;
    public OutOfMemoryError() {
    }
    public OutOfMemoryError(String message) {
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
