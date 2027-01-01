package android.os;

import java.util.ArrayList;

/**
 * In-process Binder implementation. transact() dispatches directly to the
 * local onTransact() hook; there is no kernel driver or remote proxy.
 */
public class Binder implements IBinder {
    private IInterface mOwner;
    private String mDescriptor;
    private ArrayList<DeathRecipient> mDeathRecipients;

    private static int sCallingPid = 0;
    private static int sCallingUid = 0;
    private static long sIdentityToken = 0;

    public Binder() {}

    public void attachInterface(IInterface owner, String descriptor) {
        mOwner = owner;
        mDescriptor = descriptor;
    }

    public IInterface queryLocalInterface(String descriptor) {
        if (mDescriptor == null || mDescriptor.equals(descriptor)) {
            return mOwner;
        }
        return null;
    }

    public String getInterfaceDescriptor() {
        return mDescriptor;
    }

    public boolean transact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
        if (data != null) {
            data.setDataPosition(0);
        }
        return onTransact(code, data, reply, flags);
    }

    public boolean onTransact(int code, Parcel data, Parcel reply, int flags) throws RemoteException {
        return false;
    }

    public boolean pingBinder() {
        return true;
    }

    public boolean isBinderAlive() {
        return true;
    }

    public void linkToDeath(DeathRecipient recipient, int flags) throws RemoteException {
        if (recipient == null) {
            throw new NullPointerException("recipient");
        }
        if (mDeathRecipients == null) {
            mDeathRecipients = new ArrayList<DeathRecipient>();
        }
        if (!mDeathRecipients.contains(recipient)) {
            mDeathRecipients.add(recipient);
        }
    }

    public boolean unlinkToDeath(DeathRecipient recipient, int flags) {
        if (mDeathRecipients == null) {
            return true;
        }
        return mDeathRecipients.remove(recipient);
    }

    public static int getCallingPid() {
        return sCallingPid;
    }

    public static int getCallingUid() {
        return sCallingUid;
    }

    public static void clearCallingIdentity() {
        sIdentityToken++;
    }

    public static void restoreCallingIdentity(long token) {
    }

    public static boolean isProxy() {
        return false;
    }

    public static void flushPendingCommands() {
    }
}
