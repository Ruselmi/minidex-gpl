package android.net;

public class NetworkInfo {
    public static final int TYPE_NONE = -1;
    public static final int TYPE_MOBILE = 0;
    public static final int TYPE_WIFI = 1;
    public static final int TYPE_WIMAX = 6;
    public static final int TYPE_ETHERNET = 9;
    public static final int TYPE_VPN = 17;

    public static final class State {
        public static final State CONNECTING = new State("CONNECTING");
        public static final State CONNECTED = new State("CONNECTED");
        public static final State SUSPENDED = new State("SUSPENDED");
        public static final State DISCONNECTING = new State("DISCONNECTING");
        public static final State DISCONNECTED = new State("DISCONNECTED");
        public static final State UNKNOWN = new State("UNKNOWN");

        private final String name;

        private State(String name) {
            this.name = name;
        }

        public String name() {
            return name;
        }

        public String toString() {
            return name;
        }
    }

    public static final class DetailedState {
        public static final DetailedState IDLE = new DetailedState("IDLE");
        public static final DetailedState SCANNING = new DetailedState("SCANNING");
        public static final DetailedState CONNECTING = new DetailedState("CONNECTING");
        public static final DetailedState AUTHENTICATING = new DetailedState("AUTHENTICATING");
        public static final DetailedState OBTAINING_IPADDR = new DetailedState("OBTAINING_IPADDR");
        public static final DetailedState VERIFYING_POOR_LINK = new DetailedState("VERIFYING_POOR_LINK");
        public static final DetailedState CAPTIVE_PORTAL_CHECK = new DetailedState("CAPTIVE_PORTAL_CHECK");
        public static final DetailedState CONNECTED = new DetailedState("CONNECTED");
        public static final DetailedState SUSPENDED = new DetailedState("SUSPENDED");
        public static final DetailedState DISCONNECTING = new DetailedState("DISCONNECTING");
        public static final DetailedState DISCONNECTED = new DetailedState("DISCONNECTED");
        public static final DetailedState FAILED = new DetailedState("FAILED");
        public static final DetailedState BLOCKED = new DetailedState("BLOCKED");

        private final String name;

        private DetailedState(String name) {
            this.name = name;
        }

        public String name() {
            return name;
        }

        public String toString() {
            return name;
        }
    }

    private final int type;
    private final int subtype;
    private final String typeName;
    private final String subtypeName;
    private DetailedState detailedState = DetailedState.DISCONNECTED;
    private State state = State.DISCONNECTED;
    private boolean available;
    private boolean failover;
    private boolean roaming;
    private String extraInfo;

    public NetworkInfo(int type, int subtype, String typeName, String subtypeName) {
        this.type = type;
        this.subtype = subtype;
        this.typeName = typeName;
        this.subtypeName = subtypeName;
    }

    public int getType() {
        return type;
    }

    public int getSubtype() {
        return subtype;
    }

    public String getTypeName() {
        return typeName;
    }

    public String getSubtypeName() {
        return subtypeName;
    }

    public boolean isConnected() {
        return state == State.CONNECTED;
    }

    public boolean isConnectedOrConnecting() {
        return state == State.CONNECTED || state == State.CONNECTING;
    }

    public boolean isAvailable() {
        return available;
    }

    public boolean isFailover() {
        return failover;
    }

    public boolean isRoaming() {
        return roaming;
    }

    public DetailedState getDetailedState() {
        return detailedState;
    }

    public State getState() {
        return state;
    }

    public String getExtraInfo() {
        return extraInfo;
    }

    public void setDetailedState(DetailedState detailedState) {
        this.detailedState = detailedState;
    }

    public String toString() {
        return "NetworkInfo{" + typeName + ":" + detailedState + "}";
    }
}
