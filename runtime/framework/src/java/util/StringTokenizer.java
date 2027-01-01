package java.util;

public class StringTokenizer {
    private final String[] tokens;
    private int index;

    public StringTokenizer(String str, String delim) {
        ArrayList<String> out = new ArrayList<String>();
        int start = -1;
        for (int i = 0; i < str.length(); i++) {
            char c = str.charAt(i);
            boolean isDelim = delim.indexOf(c) >= 0;
            if (!isDelim && start < 0) {
                start = i;
            } else if (isDelim && start >= 0) {
                out.add(str.substring(start, i));
                start = -1;
            }
        }
        if (start >= 0) {
            out.add(str.substring(start));
        }
        tokens = new String[out.size()];
        for (int i = 0; i < tokens.length; i++) {
            tokens[i] = out.get(i);
        }
    }

    public StringTokenizer(String str) {
        this(str, " \t\n\r\f");
    }

    public boolean hasMoreTokens() {
        return index < tokens.length;
    }

    public boolean hasMoreElements() {
        return hasMoreTokens();
    }

    public String nextToken() {
        if (index >= tokens.length) {
            throw new NoSuchElementException();
        }
        return tokens[index++];
    }

    public Object nextElement() {
        return nextToken();
    }

    public int countTokens() {
        return tokens.length - index;
    }
}
