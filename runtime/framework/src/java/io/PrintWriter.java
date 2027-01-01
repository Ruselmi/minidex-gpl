package java.io;

public class PrintWriter {
    private final StringBuilder out = new StringBuilder();
    private final Writer target;
    private boolean error;

    public PrintWriter(Writer out) {
        this.target = out;
    }

    public PrintWriter(OutputStream out) {
        this.target = null;
    }

    public void print(Object o) {
        write(String.valueOf(o));
    }

    public void print(String s) {
        write(s == null ? "null" : s);
    }

    public void print(int i) {
        write(String.valueOf(i));
    }

    public void print(long l) {
        write(String.valueOf(l));
    }

    public void print(float f) {
        write(String.valueOf(f));
    }

    public void print(double d) {
        write(String.valueOf(d));
    }

    public void print(boolean b) {
        write(String.valueOf(b));
    }

    public void print(char c) {
        write(String.valueOf(c));
    }

    public void print(char[] c) {
        write(new String(c));
    }

    public void println() {
        write("\n");
    }

    public void println(Object o) {
        write(String.valueOf(o));
        write("\n");
    }

    public void println(String s) {
        write(s == null ? "null" : s);
        write("\n");
    }

    public void println(int i) {
        write(String.valueOf(i));
        write("\n");
    }

    public void println(long l) {
        write(String.valueOf(l));
        write("\n");
    }

    public void println(float f) {
        write(String.valueOf(f));
        write("\n");
    }

    public void println(double d) {
        write(String.valueOf(d));
        write("\n");
    }

    public void println(boolean b) {
        write(String.valueOf(b));
        write("\n");
    }

    public void println(char c) {
        write(String.valueOf(c));
        write("\n");
    }

    public void println(char[] c) {
        write(new String(c));
        write("\n");
    }

    public void write(String s) {
        if (target != null) {
            try {
                target.write(s);
            } catch (IOException e) {
                error = true;
            }
        }
        out.append(s);
    }

    public void write(int c) {
        write(String.valueOf((char) c));
    }

    public void write(char[] cbuf) {
        write(new String(cbuf));
    }

    public void write(char[] cbuf, int off, int len) {
        write(new String(cbuf, off, len));
    }

    public void write(String s, int off, int len) {
        write(s.substring(off, off + len));
    }

    public void flush() {
        if (target != null) {
            try {
                target.flush();
            } catch (IOException e) {
                error = true;
            }
        }
    }

    public void close() {
        flush();
    }

    public boolean checkError() {
        return error;
    }

    public PrintWriter printf(String format, Object... args) {
        write(String.format(format, args));
        return this;
    }

    public PrintWriter format(String format, Object... args) {
        write(String.format(format, args));
        return this;
    }

    public String toString() {
        return out.toString();
    }
}
