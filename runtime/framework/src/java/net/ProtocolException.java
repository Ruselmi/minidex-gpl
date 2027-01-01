package java.net;

public class ProtocolException extends java.io.IOException {
    private String detailMessage;
    public ProtocolException(String message) {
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
