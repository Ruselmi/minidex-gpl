package android.net;

public class NetworkRequest {
    private int[] capabilities = new int[0];
    private int[] transports = new int[0];

    public NetworkRequest() {}

    public static class Builder {
        private final NetworkRequest request = new NetworkRequest();

        public Builder() {}

        public Builder addCapability(int capability) {
            request.capabilities = append(request.capabilities, capability);
            return this;
        }

        public Builder removeCapability(int capability) {
            return this;
        }

        public Builder addTransportType(int transportType) {
            request.transports = append(request.transports, transportType);
            return this;
        }

        public Builder removeTransportType(int transportType) {
            return this;
        }

        public NetworkRequest build() {
            NetworkRequest copy = new NetworkRequest();
            copy.capabilities = request.capabilities;
            copy.transports = request.transports;
            return copy;
        }

        private static int[] append(int[] arr, int value) {
            int[] out = new int[arr.length + 1];
            for (int i = 0; i < arr.length; i++) {
                out[i] = arr[i];
            }
            out[arr.length] = value;
            return out;
        }
    }

    public int[] getCapabilities() {
        return capabilities;
    }

    public int[] getTransports() {
        return transports;
    }
}
