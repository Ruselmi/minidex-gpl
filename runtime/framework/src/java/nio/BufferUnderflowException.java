package java.nio;

public class BufferUnderflowException extends RuntimeException {
    private String detailMessage;
    public BufferUnderflowException() {
    }

    public String getMessage() {
        String m = detailMessage;
        if (m != null) {
            return m;
        }
        return super.getMessage();
    }
}
