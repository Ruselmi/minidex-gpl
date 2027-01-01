package java.lang;

public class InterruptedException extends Exception {
    private String detailMessage;
    public InterruptedException() {
    }
    public InterruptedException(String message) {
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
