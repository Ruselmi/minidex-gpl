package android.net;

import java.util.ArrayList;
import java.util.List;

public class Uri {
    public static final Uri EMPTY = new Uri("");

    private final String raw;
    private String scheme = "";
    private String authority = "";
    private String host = "";
    private int port = -1;
    private String path = "";
    private String query;
    private String fragment;
    private boolean hierarchical;

    private Uri(String uriString) {
        this.raw = uriString == null ? "" : uriString;
        parse();
    }

    public static Uri parse(String uriString) {
        return new Uri(uriString);
    }

    public static Uri fromParts(String scheme, String ssp, String fragment) {
        String s = (scheme == null ? "" : scheme) + "://" + (ssp == null ? "" : ssp);
        if (fragment != null) {
            s = s + "#" + fragment;
        }
        return new Uri(s);
    }

    public static Uri withAppendedPath(Uri baseUri, String pathSegment) {
        if (baseUri == null) {
            return null;
        }
        return new Uri(baseUri.toString() + "/" + pathSegment);
    }

    public Builder buildUpon() {
        Builder b = new Builder();
        b.scheme = scheme.length() == 0 ? null : scheme;
        b.authority = authority.length() == 0 ? null : authority;
        b.path = path.length() == 0 ? null : path;
        b.query = query;
        b.fragment = fragment;
        return b;
    }

    public static String encode(String s) {
        return encode(s, null);
    }

    public static String encode(String s, String allow) {
        if (s == null) {
            return null;
        }
        StringBuilder sb = new StringBuilder();
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            boolean ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')
                    || (c >= '0' && c <= '9') || c == '_' || c == '-' || c == '!'
                    || c == '.' || c == '~' || c == '\'' || c == '(' || c == ')';
            if (!ok && allow != null && allow.indexOf(c) >= 0) {
                ok = true;
            }
            if (ok) {
                sb.append(c);
            } else {
                sb.append('%');
                sb.append(HEX[(c >> 4) & 0xf]);
                sb.append(HEX[c & 0xf]);
            }
        }
        return sb.toString();
    }

    private static final char[] HEX = {'0', '1', '2', '3', '4', '5', '6', '7',
            '8', '9', 'A', 'B', 'C', 'D', 'E', 'F'};

    public static String decode(String s) {
        return decodeInner(s);
    }

    private static String decodeInner(String s) {
        if (s == null) {
            return null;
        }
        if (s.indexOf('%') < 0 && s.indexOf('+') < 0) {
            return s;
        }
        StringBuilder sb = new StringBuilder();
        int i = 0;
        while (i < s.length()) {
            char c = s.charAt(i);
            if (c == '+') {
                sb.append(' ');
                i++;
            } else if (c == '%' && i + 2 < s.length()) {
                int hi = hex(s.charAt(i + 1));
                int lo = hex(s.charAt(i + 2));
                if (hi >= 0 && lo >= 0) {
                    sb.append((char) ((hi << 4) | lo));
                    i += 3;
                } else {
                    sb.append(c);
                    i++;
                }
            } else {
                sb.append(c);
                i++;
            }
        }
        return sb.toString();
    }

    public static class Builder {
        private String scheme;
        private String authority;
        private String path;
        private String query;
        private String fragment;
        private ArrayList<String> pathSegments;

        public Builder() {}

        public Builder scheme(String scheme) {
            this.scheme = scheme;
            return this;
        }

        public Builder opaquePart(String opaquePart) {
            this.path = opaquePart;
            return this;
        }

        public Builder encodedOpaquePart(String opaquePart) {
            this.path = opaquePart;
            return this;
        }

        public Builder authority(String authority) {
            this.authority = authority;
            return this;
        }

        public Builder encodedAuthority(String authority) {
            this.authority = authority;
            return this;
        }

        public Builder path(String path) {
            this.path = path;
            this.pathSegments = null;
            return this;
        }

        public Builder encodedPath(String path) {
            this.path = path;
            this.pathSegments = null;
            return this;
        }

        public Builder appendPath(String newSegment) {
            if (pathSegments == null) {
                pathSegments = new ArrayList<String>();
                if (path != null && path.length() > 1) {
                    String p = path.startsWith("/") ? path.substring(1) : path;
                    int start = 0;
                    while (true) {
                        int slash = p.indexOf('/', start);
                        if (slash < 0) {
                            pathSegments.add(p.substring(start));
                            break;
                        }
                        pathSegments.add(p.substring(start, slash));
                        start = slash + 1;
                    }
                }
            }
            pathSegments.add(newSegment);
            return this;
        }

        public Builder appendEncodedPath(String newSegment) {
            return appendPath(newSegment);
        }

        public Builder query(String query) {
            this.query = query;
            return this;
        }

        public Builder encodedQuery(String query) {
            this.query = query;
            return this;
        }

        public Builder appendQueryParameter(String key, String value) {
            String pair = encode(key) + "=" + encode(value);
            if (query == null || query.length() == 0) {
                query = pair;
            } else {
                query = query + "&" + pair;
            }
            return this;
        }

        public Builder clearQuery() {
            query = null;
            return this;
        }

        public Builder fragment(String fragment) {
            this.fragment = fragment;
            return this;
        }

        public Builder encodedFragment(String fragment) {
            this.fragment = fragment;
            return this;
        }

        public Uri build() {
            String s = "";
            if (scheme != null) {
                s = s + scheme + ":";
            }
            if (authority != null) {
                s = s + "//" + authority;
            }
            if (pathSegments != null) {
                String p = "/";
                for (int i = 0; i < pathSegments.size(); i++) {
                    if (i > 0) {
                        p = p + "/";
                    }
                    p = p + pathSegments.get(i);
                }
                s = s + p;
            } else if (path != null) {
                s = s + path;
            }
            if (query != null) {
                s = s + "?" + query;
            }
            if (fragment != null) {
                s = s + "#" + fragment;
            }
            return new Uri(s);
        }

        public String toString() {
            return build().toString();
        }
    }

    private void parse() {
        String s = raw;
        int hash = s.indexOf('#');
        if (hash >= 0) {
            fragment = s.substring(hash + 1);
            s = s.substring(0, hash);
        }
        int qm = s.indexOf('?');
        if (qm >= 0) {
            query = s.substring(qm + 1);
            s = s.substring(0, qm);
        }
        int colon = s.indexOf(':');
        int slash = s.indexOf('/');
        if (colon > 0 && (slash < 0 || colon < slash)) {
            scheme = s.substring(0, colon);
            s = s.substring(colon + 1);
        }
        if (s.startsWith("//")) {
            hierarchical = true;
            s = s.substring(2);
            int slash2 = s.indexOf('/');
            if (slash2 >= 0) {
                authority = s.substring(0, slash2);
                path = s.substring(slash2);
            } else {
                authority = s;
                path = "";
            }
            parseAuthority();
        } else {
            path = s;
            hierarchical = true;
        }
    }

    private void parseAuthority() {
        String a = authority;
        int at = a.indexOf('@');
        if (at >= 0) {
            a = a.substring(at + 1);
        }
        int colon = a.lastIndexOf(':');
        if (colon >= 0 && colon != a.length() - 1) {
            String portPart = a.substring(colon + 1);
            int p = parsePort(portPart);
            if (p >= 0) {
                host = a.substring(0, colon);
                port = p;
                return;
            }
        }
        host = a;
        port = -1;
    }

    private static int parsePort(String s) {
        if (s.length() == 0) {
            return -1;
        }
        int value = 0;
        for (int i = 0; i < s.length(); i++) {
            char c = s.charAt(i);
            if (c < '0' || c > '9') {
                return -1;
            }
            value = value * 10 + (c - '0');
            if (value > 65535) {
                return -1;
            }
        }
        return value;
    }

    public String getScheme() {
        return scheme.length() == 0 ? null : scheme;
    }

    public String getAuthority() {
        return authority.length() == 0 ? null : authority;
    }

    public String getHost() {
        return host.length() == 0 ? null : host;
    }

    public int getPort() {
        return port;
    }

    public String getPath() {
        return path;
    }

    public String getEncodedPath() {
        return path;
    }

    public String getQuery() {
        return query;
    }

    public String getFragment() {
        return fragment;
    }

    public String getLastPathSegment() {
        if (path == null || path.length() == 0) {
            return null;
        }
        String p = path;
        if (p.startsWith("/")) {
            p = p.substring(1);
        }
        int slash = p.lastIndexOf('/');
        if (slash >= 0) {
            p = p.substring(slash + 1);
        }
        return p.length() == 0 ? null : p;
    }

    public List<String> getPathSegments() {
        ArrayList<String> out = new ArrayList<String>();
        if (path == null) {
            return out;
        }
        String p = path;
        if (p.startsWith("/")) {
            p = p.substring(1);
        }
        if (p.length() == 0) {
            return out;
        }
        int start = 0;
        while (true) {
            int slash = p.indexOf("/", start);
            if (slash < 0) {
                out.add(p.substring(start));
                break;
            }
            out.add(p.substring(start, slash));
            start = slash + 1;
        }
        return out;
    }

    public String getQueryParameter(String key) {
        if (query == null || key == null) {
            return null;
        }
        int start = 0;
        while (start <= query.length()) {
            int amp = query.indexOf("&", start);
            int end = amp < 0 ? query.length() : amp;
            if (end > start) {
                int eq = query.indexOf("=", start);
                int nameEnd = (eq >= 0 && eq < end) ? eq : end;
                String name = query.substring(start, nameEnd);
                if (name.equals(key)) {
                    if (eq >= 0 && eq < end) {
                        return decode(query.substring(eq + 1, end));
                    }
                    return "";
                }
            }
            if (amp < 0) {
                break;
            }
            start = amp + 1;
        }
        return null;
    }
    private static int hex(char c) {
        if (c >= '0' && c <= '9') {
            return c - '0';
        }
        if (c >= 'a' && c <= 'f') {
            return c - 'a' + 10;
        }
        if (c >= 'A' && c <= 'F') {
            return c - 'A' + 10;
        }
        return -1;
    }

    public String toString() {
        return raw;
    }

    public boolean equals(Object o) {
        if (!(o instanceof Uri)) {
            return false;
        }
        return raw.equals(((Uri) o).raw);
    }

    public int hashCode() {
        return raw.hashCode();
    }

    public static android.net.Uri fromFile(java.io.File p0) { return null; }
    public java.lang.String getEncodedQuery() { return null; }
    public java.util.Set getQueryParameterNames() { return null; }
    public java.lang.String getSchemeSpecificPart() { return null; }
    public boolean isHierarchical() { return false; }
}
