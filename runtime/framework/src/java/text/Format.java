package java.text;

public abstract class Format {
    public final String format(Object obj) {
        return format(obj, new StringBuffer(), new java.text.FieldPosition(0)).toString();
    }

    public abstract StringBuffer format(Object obj, StringBuffer toAppendTo, java.text.FieldPosition pos);
}
