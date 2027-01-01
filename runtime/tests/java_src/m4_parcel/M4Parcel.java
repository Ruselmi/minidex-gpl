import android.os.Binder;
import android.os.Bundle;
import android.os.IBinder;
import android.os.IInterface;
import android.os.Parcel;
import android.os.Parcelable;
import android.os.RemoteException;

// Fixture source for tests/m4_parcel.rs.
// Exercises Parcel round trips and local Binder transact dispatch.
public class M4Parcel {
    public static class Item implements Parcelable {
        int id;
        String name;

        Item(int id, String name) {
            this.id = id;
            this.name = name;
        }

        public int describeContents() {
            return 0;
        }

        public void writeToParcel(Parcel dest, int flags) {
            dest.writeInt(id);
            dest.writeString(name);
        }

        public static final Parcelable.Creator<Item> CREATOR = new CreatorImpl();

        public static class CreatorImpl implements Parcelable.Creator<Item> {
            public Item createFromParcel(Parcel source) {
                return new Item(source.readInt(), source.readString());
            }

            public Item[] newArray(int size) {
                return new Item[size];
            }
        }
    }

    interface IEcho extends IInterface {
        int echo(int v) throws RemoteException;

        String describe() throws RemoteException;
    }

    static class EchoBinder extends Binder implements IEcho {
        public IBinder asBinder() {
            return this;
        }

        public int echo(int v) throws RemoteException {
            Parcel data = Parcel.obtain();
            Parcel reply = Parcel.obtain();
            try {
                data.writeInt(v);
                transact(1, data, reply, 0);
                reply.setDataPosition(0);
                return reply.readInt();
            } finally {
                data.recycle();
                reply.recycle();
            }
        }

        public String describe() throws RemoteException {
            Parcel data = Parcel.obtain();
            Parcel reply = Parcel.obtain();
            try {
                data.writeInterfaceToken("m4.IEcho");
                data.writeInt(7);
                transact(2, data, reply, 0);
                reply.setDataPosition(0);
                reply.readException();
                return reply.readString();
            } finally {
                data.recycle();
                reply.recycle();
            }
        }

        public boolean onTransact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
            if (code == 1) {
                reply.writeInt(data.readInt() * 3 + 1);
                return true;
            }
            if (code == 2) {
                data.enforceInterface("m4.IEcho");
                reply.writeNoException();
                reply.writeString("echo-binder:" + data.readInt());
                return true;
            }
            return super.onTransact(code, data, reply, flags);
        }
    }

    public static void main(String[] args) throws Exception {
        Parcel p = Parcel.obtain();
        p.writeInt(-123456789);
        p.writeInt(2147483647);
        p.writeLong(9876543210123L);
        p.writeLong(-1L);
        p.writeString("hello parcel");
        p.writeString(null);
        p.writeString("h\u00e9llo \u2713");
        p.writeString("");
        p.writeBoolean(true);
        p.writeBoolean(false);
        p.writeFloat(3.5f);
        p.writeFloat(-0.25f);
        p.writeDouble(2.718281828459045);
        p.writeByte((byte) 0xfe);
        p.writeByteArray(new byte[] { 1, 2, 3, 4 });
        p.writeByteArray(null);
        p.writeIntArray(new int[] { 10, -20, 30 });
        p.writeLongArray(new long[] { 1099511627776L, -5L });
        p.writeFloatArray(new float[] { 1.5f, -2.25f });
        p.writeDoubleArray(new double[] { 0.5, 1.25 });
        p.writeBooleanArray(new boolean[] { true, false, true });
        p.writeStringArray(new String[] { "a", null, "bc" });
        System.out.println("size:" + p.dataSize());
        System.out.println("pos:" + p.dataPosition());
        p.setDataPosition(0);
        System.out.println("int:" + p.readInt() + "," + p.readInt());
        System.out.println("long:" + p.readLong() + "," + p.readLong());
        System.out.println("str:" + p.readString());
        System.out.println("nullstr:" + p.readString());
        String utf = p.readString();
        System.out.println("utf:" + utf.length() + ":" + (int) utf.charAt(1) + ":" + (int) utf.charAt(6));
        System.out.println("empty:" + p.readString().length());
        System.out.println("bool:" + p.readBoolean() + "," + p.readBoolean());
        System.out.println("float:" + p.readFloat() + "," + p.readFloat());
        System.out.println("double:" + p.readDouble());
        System.out.println("byte:" + p.readByte());
        byte[] ba = p.readByteArray();
        System.out.println("bytes:" + ba.length + ":" + ba[0] + ":" + ba[3]);
        System.out.println("nullbytes:" + p.readByteArray());
        int[] ia = p.createIntArray();
        System.out.println("ints:" + ia.length + ":" + ia[0] + ":" + ia[1] + ":" + ia[2]);
        long[] la = p.createLongArray();
        System.out.println("longs:" + la[0] + ":" + la[1]);
        float[] fa = p.createFloatArray();
        System.out.println("floats:" + fa[0] + ":" + fa[1]);
        double[] da = p.createDoubleArray();
        System.out.println("doubles:" + da[0] + ":" + da[1]);
        boolean[] za = p.createBooleanArray();
        System.out.println("bools:" + za[0] + ":" + za[1] + ":" + za[2]);
        String[] sa = p.createStringArray();
        System.out.println("strs:" + sa.length + ":" + sa[0] + ":" + sa[1] + ":" + sa[2]);
        System.out.println("avail:" + p.dataAvail());
        p.recycle();

        Parcel m = Parcel.obtain();
        m.writeInt(42);
        m.writeString("marshalled");
        m.writeBoolean(true);
        byte[] raw = m.marshall();
        System.out.println("marshalled:" + raw.length);
        Parcel u = Parcel.obtain();
        u.unmarshall(raw, 0, raw.length);
        System.out.println("unmarshalled:" + u.dataSize() + ":" + u.readInt() + ":" + u.readString() + ":" + u.readBoolean());
        u.setDataPosition(0);
        Parcel app = Parcel.obtain();
        app.appendFrom(u, 4, raw.length - 4);
        app.setDataPosition(0);
        System.out.println("append:" + app.dataSize() + ":" + app.readString());
        m.recycle();
        u.recycle();
        app.recycle();

        Parcel a = Parcel.obtain();
        a.writeInt(1);
        a.recycle();
        Parcel b = Parcel.obtain();
        System.out.println("pool:" + (a == b) + ":" + b.dataSize() + ":" + b.dataPosition());
        b.recycle();

        Parcel pp = Parcel.obtain();
        pp.writeParcelable(new Item(7, "widget"), 0);
        pp.writeParcelable(null, 0);
        pp.setDataPosition(0);
        Item got = (Item) pp.readParcelable(M4Parcel.class.getClassLoader());
        System.out.println("parcelable:" + got.id + ":" + got.name);
        System.out.println("nullparcelable:" + pp.readParcelable(null));
        pp.recycle();

        Parcelable[] parr = new Parcelable[] { new Item(1, "one"), new Item(2, "two") };
        Parcel pq = Parcel.obtain();
        pq.writeParcelableArray(parr, 0);
        pq.setDataPosition(0);
        Parcelable[] parr2 = pq.readParcelableArray(null);
        System.out.println("parr:" + parr2.length + ":" + ((Item) parr2[0]).name + ":" + ((Item) parr2[1]).id);
        pq.recycle();

        Parcel l = Parcel.obtain();
        java.util.ArrayList<String> sl = new java.util.ArrayList<String>();
        sl.add("x");
        sl.add(null);
        sl.add("yz");
        l.writeStringList(sl);
        l.setDataPosition(0);
        java.util.ArrayList<String> sl2 = l.createStringArrayList();
        System.out.println("strlist:" + sl2.size() + ":" + sl2.get(0) + ":" + sl2.get(1) + ":" + sl2.get(2));
        l.recycle();

        Bundle bd = new Bundle();
        bd.putString("k", "v");
        bd.putInt("n", 5);
        Parcel bp2 = Parcel.obtain();
        bp2.writeBundle(bd);
        bp2.setDataPosition(0);
        Bundle bd2 = bp2.readBundle();
        System.out.println("bundle:" + bd2.getString("k") + ":" + bd2.getInt("n"));
        bp2.recycle();

        EchoBinder eb = new EchoBinder();
        eb.attachInterface(eb, "m4.IEcho");
        IEcho ie = (IEcho) eb.queryLocalInterface("m4.IEcho");
        System.out.println("iface:" + (ie == eb) + ":" + (eb.queryLocalInterface("other") == null) + ":"
                + eb.getInterfaceDescriptor());
        System.out.println("echo:" + ie.echo(5));
        System.out.println("desc:" + ie.describe());

        Parcel d = Parcel.obtain();
        Parcel r = Parcel.obtain();
        d.writeInt(10);
        boolean ok = eb.transact(1, d, r, 0);
        r.setDataPosition(0);
        System.out.println("rawtransact:" + ok + ":" + r.readInt());
        d.recycle();
        r.recycle();

        Parcel d2 = Parcel.obtain();
        Parcel r2 = Parcel.obtain();
        System.out.println("unknown:" + eb.transact(99, d2, r2, 0));
        d2.recycle();
        r2.recycle();

        Parcel bb = Parcel.obtain();
        bb.writeStrongBinder(eb);
        bb.writeStrongBinder(null);
        bb.writeStrongInterface(ie);
        bb.setDataPosition(0);
        IBinder b1 = bb.readStrongBinder();
        System.out.println("binder:" + (b1 == eb) + ":" + (bb.readStrongBinder() == null) + ":" + (bb.readStrongBinder() == eb));
        bb.recycle();

        System.out.println("alive:" + eb.pingBinder() + ":" + eb.isBinderAlive());
    }
}
