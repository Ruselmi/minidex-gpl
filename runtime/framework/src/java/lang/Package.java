package java.lang;

public class Package {
    private final String name;

    public Package(String name) {
        this.name = name;
    }

    public String getName() {
        return name;
    }

    public String getImplementationTitle() {
        return null;
    }

    public String getImplementationVersion() {
        return null;
    }

    public String getImplementationVendor() {
        return null;
    }

    public String getSpecificationTitle() {
        return null;
    }

    public String getSpecificationVersion() {
        return null;
    }

    public String getSpecificationVendor() {
        return null;
    }

    public String toString() {
        return "package " + name;
    }
}
