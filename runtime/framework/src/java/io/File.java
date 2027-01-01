package java.io;

public class File implements Comparable<File> {
    private final String path;

    public File(String pathname) {
        this.path = pathname != null ? pathname : "";
    }

    public File(String parent, String child) {
        this.path = join(parent, child);
    }

    public File(File parent, String child) {
        this.path = join(parent != null ? parent.getPath() : null, child);
    }

    private static String join(String parent, String child) {
        String c = child != null ? child : "";
        if (parent == null || parent.length() == 0) {
            return c;
        }
        if (c.length() == 0) {
            return parent;
        }
        char last = parent.charAt(parent.length() - 1);
        if (last == '/' || last == '\\') {
            return parent + c;
        }
        return parent + "/" + c;
    }

    public String getPath() {
        return path;
    }

    public String getName() {
        int slash = path.lastIndexOf('/');
        int back = path.lastIndexOf('\\');
        int i = slash > back ? slash : back;
        if (i < 0) {
            return path;
        }
        return path.substring(i + 1);
    }

    public String getParent() {
        int slash = path.lastIndexOf('/');
        int back = path.lastIndexOf('\\');
        int i = slash > back ? slash : back;
        if (i < 0) {
            return null;
        }
        if (i == 0) {
            return path.substring(0, 1);
        }
        return path.substring(0, i);
    }

    public File getParentFile() {
        String parent = getParent();
        return parent != null ? new File(parent) : null;
    }

    public String getAbsolutePath() {
        if (path.length() > 0 && path.charAt(0) == '/') {
            return path;
        }
        return "/" + path;
    }

    public File getAbsoluteFile() {
        return new File(getAbsolutePath());
    }

    public boolean isAbsolute() {
        return path.length() > 0 && path.charAt(0) == '/';
    }

    public boolean exists() {
        return false;
    }

    public boolean isDirectory() {
        return false;
    }

    public boolean isFile() {
        return false;
    }

    public boolean canRead() {
        return false;
    }

    public boolean canWrite() {
        return false;
    }

    public boolean canExecute() {
        return false;
    }

    public long length() {
        return 0L;
    }

    public long lastModified() {
        return 0L;
    }

    public boolean mkdir() {
        return false;
    }

    public boolean mkdirs() {
        return false;
    }

    public boolean delete() {
        return false;
    }

    public boolean createNewFile() {
        return false;
    }

    public boolean renameTo(File dest) {
        return false;
    }

    public String[] list() {
        return null;
    }

    public File[] listFiles() {
        return null;
    }

    public String toString() {
        return path;
    }

    public int compareTo(File other) {
        if (other == null) {
            return 1;
        }
        return path.compareTo(other.path);
    }

    public boolean equals(Object obj) {
        if (this == obj) {
            return true;
        }
        if (!(obj instanceof File)) {
            return false;
        }
        return path.equals(((File) obj).path);
    }

    public int hashCode() {
        return path.hashCode();
    }

    public static java.io.File createTempFile(java.lang.String p0, java.lang.String p1, java.io.File p2) { return null; }
    public java.io.File getCanonicalFile() { return null; }
    public java.lang.String getCanonicalPath() { return null; }
    public java.io.File[] listFiles(java.io.FilenameFilter p0) { return null; }
    public boolean setExecutable(boolean p0, boolean p1) { return false; }
    public boolean setLastModified(long p0) { return false; }
    public boolean setReadOnly() { return false; }
    public boolean setReadable(boolean p0, boolean p1) { return false; }
    public boolean setWritable(boolean p0, boolean p1) { return false; }
}
