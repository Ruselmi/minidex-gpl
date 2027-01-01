package android.net;

import java.util.ArrayList;
import java.util.List;

public final class LinkProperties {
    private String interfaceName;

    public LinkProperties() {}

    public String getInterfaceName() {
        return interfaceName;
    }

    public List getRoutes() {
        return new ArrayList();
    }

    public List getDnsServers() {
        return new ArrayList();
    }

    public List getLinkAddresses() {
        return new ArrayList();
    }

    public Object getDhcpServerAddress() {
        return null;
    }

    public String toString() {
        return "LinkProperties{}";
    }

}
