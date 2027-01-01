package java.io;

public class InputStreamReader extends Reader {
    private final InputStream in;

    public InputStreamReader(InputStream in) {
        this.in = in;
    }

    public InputStreamReader(InputStream in, String charsetName) throws UnsupportedEncodingException {
        this.in = in;
    }

    public InputStreamReader(InputStream in, java.nio.charset.Charset cs) {
        this.in = in;
    }

    public int read() throws IOException {
        return in.read();
    }

    public void close() throws IOException {
        in.close();
    }

}
