package java.io;

public class OutputStreamWriter extends Writer {
    private final OutputStream out;

    public OutputStreamWriter(OutputStream out) {
        this.out = out;
    }

    public OutputStreamWriter(OutputStream out, String charsetName) throws UnsupportedEncodingException {
        this.out = out;
    }

    public OutputStreamWriter(OutputStream out, java.nio.charset.Charset cs) {
        this.out = out;
    }

    public void write(String str, int off, int len) throws IOException {
        for (int i = 0; i < len; i++) {
            out.write(str.charAt(off + i) & 0xff);
        }
    }

    public void write(int c) throws IOException {
        out.write(c & 0xff);
    }

    public void flush() throws IOException {
        out.flush();
    }

    public void close() throws IOException {
        out.close();
    }

}
