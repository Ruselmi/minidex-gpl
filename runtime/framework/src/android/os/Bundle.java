package android.os;

public class Bundle extends BaseBundle {
    public Bundle() {}

    public Bundle(Bundle other) {
        super(other);
    }

    public Bundle(BaseBundle other) {
        super(other);
    }

    public Bundle(int p0) {}
    public java.lang.Object clone() { return null; }
    public android.os.IBinder getBinder(java.lang.String p0) { return null; }
    public byte[] getByteArray(java.lang.String p0) { return null; }
    public java.lang.CharSequence[] getCharSequenceArray(java.lang.String p0) { return null; }
    public java.lang.ClassLoader getClassLoader() { return null; }
    public android.util.SparseArray getSparseParcelableArray(java.lang.String p0) { return null; }
    public void putAll(android.os.Bundle p0) { super.putAll(p0); }
    public void putBinder(java.lang.String p0, android.os.IBinder p1) {}
    public void putByteArray(java.lang.String p0, byte[] p1) {}
    public void putCharArray(java.lang.String p0, char[] p1) {}
    public void putCharSequenceArray(java.lang.String p0, java.lang.CharSequence[] p1) {}
    public void putFloatArray(java.lang.String p0, float[] p1) {}
    public void putShortArray(java.lang.String p0, short[] p1) {}
    public void putSize(java.lang.String p0, android.util.Size p1) {}
    public void putSizeF(java.lang.String p0, android.util.SizeF p1) {}
    public void putSparseParcelableArray(java.lang.String p0, android.util.SparseArray p1) {}
    public void readFromParcel(android.os.Parcel p0) {}
    public void setClassLoader(java.lang.ClassLoader p0) {}
    public java.lang.String toString() { return null; }
    public void writeToParcel(android.os.Parcel p0, int p1) {}
}
