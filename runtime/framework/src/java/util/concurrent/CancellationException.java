package java.util.concurrent;

public class CancellationException extends IllegalStateException {
    private String detailMessage;
    public CancellationException(String message) {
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
