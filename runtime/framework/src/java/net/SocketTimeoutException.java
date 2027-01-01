package java.net;

public class SocketTimeoutException extends java.io.IOException {
    private String detailMessage;
    public SocketTimeoutException(String message) {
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
