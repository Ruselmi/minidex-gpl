package java.text;

public class ParseException extends Exception {
    public ParseException(String message, int errorOffset) {
        super(message);
    }
}
