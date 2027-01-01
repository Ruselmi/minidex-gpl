package android.content;

import android.database.Cursor;
import android.net.Uri;

import java.io.InputStream;
import java.io.OutputStream;

public class ContentResolver {
    public static final String SCHEME_CONTENT = "content";
    public static final String SCHEME_ANDROID_RESOURCE = "android.resource";
    public static final String SCHEME_FILE = "file";

    private final Context context;

    public ContentResolver(Context context) {
        this.context = context;
    }

    public Context getContext() {
        return context;
    }

    public Cursor query(Uri uri, String[] projection, String selection, String[] selectionArgs, String sortOrder) {
        return null;
    }

    public Cursor query(Uri uri, String[] projection, String selection, String[] selectionArgs,
            String sortOrder, String limit) {
        return null;
    }

    public Uri insert(Uri uri, ContentValues values) {
        return null;
    }

    public int bulkInsert(Uri uri, ContentValues[] values) {
        return 0;
    }

    public int update(Uri uri, ContentValues values, String selection, String[] selectionArgs) {
        return 0;
    }

    public int delete(Uri uri, String selection, String[] selectionArgs) {
        return 0;
    }

    public String getType(Uri url) {
        return null;
    }

    public InputStream openInputStream(Uri uri) {
        return null;
    }

    public OutputStream openOutputStream(Uri uri) {
        return null;
    }

    public void notifyChange(Uri uri, Object observer) {}

    public void notifyChange(Uri uri, Object observer, boolean syncToNetwork) {}

    public android.os.Bundle call(android.net.Uri p0, java.lang.String p1, java.lang.String p2, android.os.Bundle p3) { return null; }
    public android.content.res.AssetFileDescriptor openAssetFileDescriptor(android.net.Uri p0, java.lang.String p1) { return null; }
    public android.os.ParcelFileDescriptor openFileDescriptor(android.net.Uri p0, java.lang.String p1) { return null; }
    public android.os.ParcelFileDescriptor openFileDescriptor(android.net.Uri p0, java.lang.String p1, android.os.CancellationSignal p2) { return null; }
    public android.content.res.AssetFileDescriptor openTypedAssetFileDescriptor(android.net.Uri p0, java.lang.String p1, android.os.Bundle p2) { return null; }
    public android.database.Cursor query(android.net.Uri p0, java.lang.String[] p1, java.lang.String p2, java.lang.String[] p3, java.lang.String p4, android.os.CancellationSignal p5) { return null; }
    public void registerContentObserver(android.net.Uri p0, boolean p1, android.database.ContentObserver p2) {}
    public void unregisterContentObserver(android.database.ContentObserver p0) {}
}
