package java.lang;

public class IllegalThreadStateException extends IllegalArgumentException {
    private String detailMessage;
    public IllegalThreadStateException(String message) {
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
