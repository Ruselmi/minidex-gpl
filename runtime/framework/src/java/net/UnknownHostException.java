package java.net;

public class UnknownHostException extends java.io.IOException {
    private String detailMessage;
    public UnknownHostException(String message) {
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
