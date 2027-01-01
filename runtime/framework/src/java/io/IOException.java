package java.io;

public class IOException extends Exception {
    public IOException() {
        super();
    }

    public IOException(String message) {
        super(message);
    }

    public IOException(String message, Throwable cause) {
        super(message);
    }

    public IOException(Throwable cause) {
        super(cause == null ? null : String.valueOf(cause));
    }
}
