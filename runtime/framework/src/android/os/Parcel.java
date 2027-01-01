package android.os;

import java.util.ArrayList;
import java.util.HashMap;

/**
 * In-memory IPC parcel backed by a growable byte array.
 *
 * Values are written little-endian at the current data position; the data size
 * tracks the high-water mark of writes. The encoding is self-consistent within
 * this runtime (writeInt/readInt, writeString/readString, ...) rather than
 * byte-compatible with Android's libbinder.
 */
public class Parcel {
    private static final int POOL_MAX = 8;
    private static final Parcel[] POOL = new Parcel[POOL_MAX];
    private static int poolCount = 0;

    private static final ArrayList<IBinder> BINDERS = new ArrayList<IBinder>();

    private byte[] data;
    private int dataSize;
    private int position;

    public Parcel() {
        data = new byte[64];
        dataSize = 0;
        position = 0;
    }

    public static Parcel obtain() {
        if (poolCount > 0) {
            poolCount--;
            Parcel p = POOL[poolCount];
            POOL[poolCount] = null;
            p.position = 0;
            p.dataSize = 0;
            return p;
        }
        return new Parcel();
    }

    public void recycle() {
        position = 0;
        dataSize = 0;
        if (poolCount < POOL_MAX) {
            POOL[poolCount] = this;
            poolCount++;
        }
    }

    // ------------------------------------------------------------------
    // raw buffer helpers
    // ------------------------------------------------------------------

    private void ensure(int extra) {
        int need = position + extra;
        if (need <= data.length) {
            return;
        }
        int cap = data.length;
        if (cap < 16) {
            cap = 16;
        }
        while (cap < need) {
            cap = cap * 2;
        }
        byte[] nd = new byte[cap];
        int copy = dataSize;
        if (position > copy) {
            copy = position;
        }
        if (copy > 0) {
            System.arraycopy(data, 0, nd, 0, copy);
        }
        data = nd;
    }

    private boolean has(int count) {
        return position >= 0 && count >= 0 && position + count <= dataSize;
    }

    private void putByteRaw(byte v) {
        ensure(1);
        data[position] = v;
        position++;
        if (position > dataSize) {
            dataSize = position;
        }
    }

    private byte getByteRaw() {
        if (!has(1)) {
            position = dataSize;
            return 0;
        }
        byte v = data[position];
        position++;
        return v;
    }

    private void putIntRaw(int v) {
        ensure(4);
        data[position] = (byte) (v & 0xff);
        data[position + 1] = (byte) ((v >>> 8) & 0xff);
        data[position + 2] = (byte) ((v >>> 16) & 0xff);
        data[position + 3] = (byte) ((v >>> 24) & 0xff);
        position += 4;
        if (position > dataSize) {
            dataSize = position;
        }
    }

    private int getIntRaw() {
        if (!has(4)) {
            position = dataSize;
            return 0;
        }
        int v = (data[position] & 0xff)
                | ((data[position + 1] & 0xff) << 8)
                | ((data[position + 2] & 0xff) << 16)
                | ((data[position + 3] & 0xff) << 24);
        position += 4;
        return v;
    }

    private void putCharRaw(char c) {
        ensure(2);
        data[position] = (byte) (c & 0xff);
        data[position + 1] = (byte) ((c >>> 8) & 0xff);
        position += 2;
        if (position > dataSize) {
            dataSize = position;
        }
    }

    private char getCharRaw() {
        if (!has(2)) {
            position = dataSize;
            return 0;
        }
        char c = (char) ((data[position] & 0xff) | ((data[position + 1] & 0xff) << 8));
        position += 2;
        return c;
    }

    // ------------------------------------------------------------------
    // header / position
    // ------------------------------------------------------------------

    public int dataSize() {
        return dataSize;
    }

    public int dataPosition() {
        return position;
    }

    public void setDataPosition(int pos) {
        if (pos < 0) {
            pos = 0;
        }
        if (pos > dataSize) {
            pos = dataSize;
        }
        position = pos;
    }

    public void setDataSize(int size) {
        if (size < 0) {
            size = 0;
        }
        if (size > data.length) {
            int save = position;
            position = size;
            ensure(0);
            position = save;
            dataSize = size;
        } else {
            dataSize = size;
        }
        if (position > dataSize) {
            position = dataSize;
        }
    }

    public int dataAvail() {
        return dataSize - position;
    }

    public boolean hasFileDescriptors() {
        return false;
    }

    // ------------------------------------------------------------------
    // primitives
    // ------------------------------------------------------------------

    public void writeInt(int value) {
        putIntRaw(value);
    }

    public int readInt() {
        return getIntRaw();
    }

    public void writeLong(long value) {
        putIntRaw((int) (value & 0xffffffffL));
        putIntRaw((int) ((value >>> 32) & 0xffffffffL));
    }

    public long readLong() {
        long lo = getIntRaw() & 0xffffffffL;
        long hi = getIntRaw() & 0xffffffffL;
        return lo | (hi << 32);
    }

    public void writeFloat(float value) {
        putIntRaw(Float.floatToIntBits(value));
    }

    public float readFloat() {
        return Float.intBitsToFloat(getIntRaw());
    }

    public void writeDouble(double value) {
        writeLong(Double.doubleToLongBits(value));
    }

    public double readDouble() {
        return Double.longBitsToDouble(readLong());
    }

    public void writeBoolean(boolean val) {
        putIntRaw(val ? 1 : 0);
    }

    public boolean readBoolean() {
        return getIntRaw() != 0;
    }

    public void writeByte(byte value) {
        putByteRaw(value);
    }

    public byte readByte() {
        return getByteRaw();
    }

    public void writeString(String value) {
        if (value == null) {
            putIntRaw(-1);
            return;
        }
        int n = value.length();
        putIntRaw(n);
        ensure(n * 2);
        for (int i = 0; i < n; i++) {
            putCharRaw(value.charAt(i));
        }
    }

    public String readString() {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        if (!has(n * 2)) {
            position = dataSize;
            return null;
        }
        char[] cs = new char[n];
        for (int i = 0; i < n; i++) {
            cs[i] = getCharRaw();
        }
        return new String(cs);
    }

    public void writeCharSequence(CharSequence val) {
        writeString(val == null ? null : val.toString());
    }

    public CharSequence readCharSequence() {
        return readString();
    }

    // ------------------------------------------------------------------
    // arrays
    // ------------------------------------------------------------------

    public void writeByteArray(byte[] b) {
        if (b == null) {
            putIntRaw(-1);
            return;
        }
        writeByteArray(b, 0, b.length);
    }

    public void writeByteArray(byte[] b, int offset, int len) {
        if (b == null) {
            putIntRaw(-1);
            return;
        }
        putIntRaw(len);
        ensure(len);
        System.arraycopy(b, offset, data, position, len);
        position += len;
        if (position > dataSize) {
            dataSize = position;
        }
    }

    public byte[] readByteArray() {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        if (!has(n)) {
            position = dataSize;
            return null;
        }
        byte[] out = new byte[n];
        System.arraycopy(data, position, out, 0, n);
        position += n;
        return out;
    }

    public byte[] createByteArray() {
        return readByteArray();
    }

    public void readByteArray(byte[] val) {
        byte[] src = readByteArray();
        if (src != null && val != null) {
            int n = src.length;
            if (n > val.length) {
                n = val.length;
            }
            System.arraycopy(src, 0, val, 0, n);
        }
    }

    public void writeIntArray(int[] val) {
        if (val == null) {
            putIntRaw(-1);
            return;
        }
        putIntRaw(val.length);
        for (int i = 0; i < val.length; i++) {
            putIntRaw(val[i]);
        }
    }

    public void readIntArray(int[] val) {
        if (!has(4)) {
            position = dataSize;
            return;
        }
        int n = getIntRaw();
        if (n < 0) {
            return;
        }
        for (int i = 0; i < n; i++) {
            int v = getIntRaw();
            if (val != null && i < val.length) {
                val[i] = v;
            }
        }
    }

    public int[] createIntArray() {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        int[] out = new int[n];
        for (int i = 0; i < n; i++) {
            out[i] = getIntRaw();
        }
        return out;
    }

    public void writeLongArray(long[] val) {
        if (val == null) {
            putIntRaw(-1);
            return;
        }
        putIntRaw(val.length);
        for (int i = 0; i < val.length; i++) {
            writeLong(val[i]);
        }
    }

    public long[] createLongArray() {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        long[] out = new long[n];
        for (int i = 0; i < n; i++) {
            out[i] = readLong();
        }
        return out;
    }

    public void writeFloatArray(float[] val) {
        if (val == null) {
            putIntRaw(-1);
            return;
        }
        putIntRaw(val.length);
        for (int i = 0; i < val.length; i++) {
            writeFloat(val[i]);
        }
    }

    public float[] createFloatArray() {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        float[] out = new float[n];
        for (int i = 0; i < n; i++) {
            out[i] = readFloat();
        }
        return out;
    }

    public void writeDoubleArray(double[] val) {
        if (val == null) {
            putIntRaw(-1);
            return;
        }
        putIntRaw(val.length);
        for (int i = 0; i < val.length; i++) {
            writeDouble(val[i]);
        }
    }

    public double[] createDoubleArray() {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        double[] out = new double[n];
        for (int i = 0; i < n; i++) {
            out[i] = readDouble();
        }
        return out;
    }

    public void writeBooleanArray(boolean[] val) {
        if (val == null) {
            putIntRaw(-1);
            return;
        }
        putIntRaw(val.length);
        for (int i = 0; i < val.length; i++) {
            putByteRaw(val[i] ? (byte) 1 : (byte) 0);
        }
    }

    public boolean[] createBooleanArray() {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        boolean[] out = new boolean[n];
        for (int i = 0; i < n; i++) {
            out[i] = getByteRaw() != 0;
        }
        return out;
    }

    public void readBooleanArray(boolean[] val) {
        if (!has(4)) {
            position = dataSize;
            return;
        }
        int n = getIntRaw();
        if (n < 0) {
            return;
        }
        for (int i = 0; i < n; i++) {
            boolean v = getByteRaw() != 0;
            if (val != null && i < val.length) {
                val[i] = v;
            }
        }
    }

    public void writeStringArray(String[] val) {
        if (val == null) {
            putIntRaw(-1);
            return;
        }
        putIntRaw(val.length);
        for (int i = 0; i < val.length; i++) {
            writeString(val[i]);
        }
    }

    public void readStringArray(String[] val) {
        if (!has(4)) {
            position = dataSize;
            return;
        }
        int n = getIntRaw();
        if (n < 0) {
            return;
        }
        for (int i = 0; i < n; i++) {
            String s = readString();
            if (val != null && i < val.length) {
                val[i] = s;
            }
        }
    }

    public String[] createStringArray() {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        String[] out = new String[n];
        for (int i = 0; i < n; i++) {
            out[i] = readString();
        }
        return out;
    }

    public void writeStringList(java.util.List<String> val) {
        if (val == null) {
            putIntRaw(-1);
            return;
        }
        int n = val.size();
        putIntRaw(n);
        for (int i = 0; i < n; i++) {
            writeString(val.get(i));
        }
    }

    public void readStringList(java.util.List<String> list) {
        if (!has(4)) {
            position = dataSize;
            return;
        }
        int n = getIntRaw();
        if (n < 0) {
            return;
        }
        for (int i = 0; i < n; i++) {
            String s = readString();
            if (list != null) {
                list.add(s);
            }
        }
    }

    public java.util.ArrayList<String> createStringArrayList() {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        java.util.ArrayList<String> out = new java.util.ArrayList<String>();
        for (int i = 0; i < n; i++) {
            out.add(readString());
        }
        return out;
    }

    // ------------------------------------------------------------------
    // parcelables
    // ------------------------------------------------------------------

    public void writeParcelable(Parcelable p, int parcelableFlags) {
        if (p == null) {
            putIntRaw(0);
            return;
        }
        putIntRaw(1);
        writeString(p.getClass().getName());
        p.writeToParcel(this, parcelableFlags);
    }

    public Parcelable readParcelable(ClassLoader loader) {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int present = getIntRaw();
        if (present == 0) {
            return null;
        }
        String name = readString();
        if (name == null) {
            return null;
        }
        try {
            Class<?> cls = Class.forName(name);
            java.lang.reflect.Field f = cls.getField("CREATOR");
            try {
                f.setAccessible(true);
            } catch (Throwable ignore) {
            }
            Parcelable.Creator creator = (Parcelable.Creator) f.get(null);
            return (Parcelable) creator.createFromParcel(this);
        } catch (Throwable t) {
            return null;
        }
    }

    public void writeTypedObject(Parcelable val, int parcelableFlags) {
        if (val == null) {
            putIntRaw(0);
            return;
        }
        putIntRaw(1);
        writeParcelable(val, parcelableFlags);
    }

    public Parcelable readTypedObject(Parcelable.Creator c) {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int present = getIntRaw();
        if (present == 0 || c == null) {
            return null;
        }
        return (Parcelable) c.createFromParcel(this);
    }

    public void writeTypedArray(Parcelable[] val, int parcelableFlags) {
        if (val == null) {
            putIntRaw(-1);
            return;
        }
        putIntRaw(val.length);
        for (int i = 0; i < val.length; i++) {
            writeParcelable(val[i], parcelableFlags);
        }
    }

    public Object[] createTypedArray(Parcelable.Creator c) {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        Object[] out = new Object[n];
        for (int i = 0; i < n; i++) {
            out[i] = readTypedObject(c);
        }
        return out;
    }

    public void readTypedArray(Object[] val, Parcelable.Creator c) {
        if (!has(4)) {
            position = dataSize;
            return;
        }
        int n = getIntRaw();
        if (n < 0) {
            return;
        }
        for (int i = 0; i < n; i++) {
            Parcelable p = readTypedObject(c);
            if (val != null && i < val.length) {
                val[i] = p;
            }
        }
    }

    public Parcelable[] readParcelableArray(ClassLoader loader) {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        Parcelable[] out = new Parcelable[n];
        for (int i = 0; i < n; i++) {
            out[i] = readParcelable(loader);
        }
        return out;
    }

    public void writeParcelableArray(Parcelable[] value, int parcelableFlags) {
        if (value == null) {
            putIntRaw(-1);
            return;
        }
        putIntRaw(value.length);
        for (int i = 0; i < value.length; i++) {
            writeParcelable(value[i], parcelableFlags);
        }
    }

    public void writeTypedList(java.util.List val) {
        if (val == null) {
            putIntRaw(-1);
            return;
        }
        int n = val.size();
        putIntRaw(n);
        for (int i = 0; i < n; i++) {
            writeParcelable((Parcelable) val.get(i), 0);
        }
    }

    public void readTypedList(java.util.List list, Parcelable.Creator c) {
        if (!has(4)) {
            position = dataSize;
            return;
        }
        int n = getIntRaw();
        if (n < 0) {
            return;
        }
        for (int i = 0; i < n; i++) {
            Parcelable p = (Parcelable) c.createFromParcel(this);
            if (list != null) {
                list.add(p);
            }
        }
    }

    public java.util.ArrayList createTypedArrayList(Parcelable.Creator c) {
        if (!has(4)) {
            position = dataSize;
            return new java.util.ArrayList();
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        java.util.ArrayList out = new java.util.ArrayList();
        for (int i = 0; i < n; i++) {
            out.add(c.createFromParcel(this));
        }
        return out;
    }

    public void writeParcelableCreator(Object creator) {
        writeString(creator == null ? null : creator.getClass().getName());
    }

    // ------------------------------------------------------------------
    // bundles / maps / lists / values
    // ------------------------------------------------------------------

    public void writeBundle(Bundle value) {
        if (value == null) {
            putIntRaw(-1);
            return;
        }
        java.util.Set<String> keys = value.keySet();
        putIntRaw(keys.size());
        java.util.Iterator<String> it = keys.iterator();
        while (it.hasNext()) {
            String key = it.next();
            writeString(key);
            writeValue(value.get(key));
        }
    }

    public Bundle readBundle() {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int n = getIntRaw();
        if (n < 0) {
            return null;
        }
        Bundle b = new Bundle();
        for (int i = 0; i < n; i++) {
            String key = readString();
            Object v = readValue(null);
            b.put(key, v);
        }
        return b;
    }

    public void writeValue(Object v) {
        if (v == null) {
            putIntRaw(0);
        } else if (v instanceof String) {
            putIntRaw(1);
            writeString((String) v);
        } else if (v instanceof Integer) {
            putIntRaw(2);
            writeInt(((Integer) v).intValue());
        } else if (v instanceof Long) {
            putIntRaw(3);
            writeLong(((Long) v).longValue());
        } else if (v instanceof Boolean) {
            putIntRaw(4);
            writeBoolean(((Boolean) v).booleanValue());
        } else if (v instanceof Float) {
            putIntRaw(5);
            writeFloat(((Float) v).floatValue());
        } else if (v instanceof Double) {
            putIntRaw(6);
            writeDouble(((Double) v).doubleValue());
        } else if (v instanceof byte[]) {
            putIntRaw(7);
            writeByteArray((byte[]) v);
        } else if (v instanceof Parcelable) {
            putIntRaw(8);
            writeParcelable((Parcelable) v, 0);
        } else if (v instanceof IBinder) {
            putIntRaw(9);
            writeStrongBinder((IBinder) v);
        } else if (v instanceof Bundle) {
            putIntRaw(10);
            writeBundle((Bundle) v);
        } else if (v instanceof CharSequence) {
            putIntRaw(1);
            writeString(v.toString());
        } else {
            putIntRaw(0);
        }
    }

    public Object readValue(ClassLoader loader) {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int tag = getIntRaw();
        switch (tag) {
            case 1:
                return readString();
            case 2:
                return Integer.valueOf(readInt());
            case 3:
                return Long.valueOf(readLong());
            case 4:
                return Boolean.valueOf(readBoolean());
            case 5:
                return Float.valueOf(readFloat());
            case 6:
                return Double.valueOf(readDouble());
            case 7:
                return readByteArray();
            case 8:
                return readParcelable(loader);
            case 9:
                return readStrongBinder();
            case 10:
                return readBundle();
            default:
                return null;
        }
    }

    public void writeList(java.util.List val) {
        if (val == null) {
            putIntRaw(-1);
            return;
        }
        int n = val.size();
        putIntRaw(n);
        for (int i = 0; i < n; i++) {
            writeValue(val.get(i));
        }
    }

    public java.util.ArrayList readArrayList(ClassLoader loader) {
        if (!has(4)) {
            position = dataSize;
            return new java.util.ArrayList();
        }
        int n = getIntRaw();
        if (n < 0) {
            return new java.util.ArrayList();
        }
        java.util.ArrayList out = new java.util.ArrayList();
        for (int i = 0; i < n; i++) {
            out.add(readValue(loader));
        }
        return out;
    }

    public void writeMap(java.util.Map val) {
        if (val == null) {
            putIntRaw(-1);
            return;
        }
        putIntRaw(val.size());
        java.util.Iterator it = val.keySet().iterator();
        while (it.hasNext()) {
            Object k = it.next();
            writeValue(k);
            writeValue(val.get(k));
        }
    }

    public HashMap readHashMap(ClassLoader loader) {
        if (!has(4)) {
            position = dataSize;
            return new HashMap();
        }
        int n = getIntRaw();
        HashMap out = new HashMap();
        if (n < 0) {
            return out;
        }
        for (int i = 0; i < n; i++) {
            Object k = readValue(loader);
            Object v = readValue(loader);
            out.put(k, v);
        }
        return out;
    }

    // ------------------------------------------------------------------
    // binders and interface tokens
    // ------------------------------------------------------------------

    public void writeStrongBinder(IBinder val) {
        if (val == null) {
            putIntRaw(0);
            return;
        }
        int n = BINDERS.size();
        for (int i = 0; i < n; i++) {
            if (BINDERS.get(i) == val) {
                putIntRaw(i + 1);
                return;
            }
        }
        BINDERS.add(val);
        putIntRaw(n + 1);
    }

    public IBinder readStrongBinder() {
        if (!has(4)) {
            position = dataSize;
            return null;
        }
        int id = getIntRaw();
        if (id <= 0 || id > BINDERS.size()) {
            return null;
        }
        return BINDERS.get(id - 1);
    }

    public void writeStrongInterface(IInterface val) {
        writeStrongBinder(val == null ? null : val.asBinder());
    }

    public void writeInterfaceToken(String interfaceName) {
        writeString(interfaceName);
    }

    public void enforceInterface(String interfaceName) {
        if (!has(4)) {
            position = dataSize;
            return;
        }
        String actual = readString();
        if (actual != null && !actual.equals(interfaceName)) {
            throw new SecurityException("Binder invocation to an incorrect interface: expected "
                    + interfaceName + ", got " + actual);
        }
    }

    // ------------------------------------------------------------------
    // marshalling / append
    // ------------------------------------------------------------------

    public void appendFrom(Parcel parcel, int offset, int length) {
        if (parcel == null || length <= 0) {
            return;
        }
        if (offset < 0 || offset + length > parcel.dataSize) {
            throw new RuntimeException("appendFrom out of range");
        }
        ensure(length);
        System.arraycopy(parcel.data, offset, data, position, length);
        position += length;
        if (position > dataSize) {
            dataSize = position;
        }
    }

    public void unmarshall(byte[] in, int offset, int length) {
        if (in == null || length < 0) {
            length = 0;
        }
        int cap = length < 64 ? 64 : length;
        data = new byte[cap];
        if (length > 0) {
            System.arraycopy(in, offset, data, 0, length);
        }
        dataSize = length;
        position = 0;
    }

    public byte[] marshall() {
        byte[] out = new byte[dataSize];
        if (dataSize > 0) {
            System.arraycopy(data, 0, out, 0, dataSize);
        }
        return out;
    }

    // ------------------------------------------------------------------
    // exceptions / misc
    // ------------------------------------------------------------------

    public void writeNoException() {
        putIntRaw(0);
    }

    public void readException() {
        if (!has(4)) {
            position = dataSize;
            return;
        }
        int code = getIntRaw();
        if (code != 0) {
            throw new RuntimeException("Parcel readException code " + code);
        }
    }

    public void writeSerializable(java.io.Serializable s) {
        writeValue(s);
    }

    public java.io.Serializable readSerializable() {
        Object v = readValue(null);
        if (v instanceof java.io.Serializable) {
            return (java.io.Serializable) v;
        }
        return null;
    }
}
