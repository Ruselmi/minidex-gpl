package android.content.pm;

public class Signature {
    private byte[] bytes;

    public Signature(byte[] signature) {
        this.bytes = signature;
    }

    public byte[] toByteArray() {
        return bytes != null ? bytes : new byte[0];
    }

    public boolean equals(Object other) {
        if (this == other) {
            return true;
        }
        if (!(other instanceof Signature)) {
            return false;
        }
        byte[] a = toByteArray();
        byte[] b = ((Signature) other).toByteArray();
        if (a.length != b.length) {
            return false;
        }
        for (int i = 0; i < a.length; i++) {
            if (a[i] != b[i]) {
                return false;
            }
        }
        return true;
    }

    public int hashCode() {
        byte[] a = toByteArray();
        int h = 1;
        for (int i = 0; i < a.length; i++) {
            h = 31 * h + a[i];
        }
        return h;
    }

    public static final android.os.Parcelable.Creator<Signature> CREATOR =
            new android.os.Parcelable.Creator<Signature>() {
                public Signature createFromParcel(android.os.Parcel source) {
                    return new Signature(new byte[0]);
                }

                public Signature[] newArray(int size) {
                    return new Signature[size];
                }
            };
}
