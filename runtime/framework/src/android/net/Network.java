package android.net;

public final class Network {
    private final int netId;

    public Network(int netId) {
        this.netId = netId;
    }

    public Network() {
        this.netId = 0;
    }

    public int getNetId() {
        return netId;
    }

    public int hashCode() {
        return netId;
    }

    public boolean equals(Object obj) {
        if (this == obj) {
            return true;
        }
        if (!(obj instanceof Network)) {
            return false;
        }
        return ((Network) obj).netId == netId;
    }

    public String toString() {
        return "Network{netId=" + netId + "}";
    }
}
