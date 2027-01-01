package android.database.sqlite;

import android.content.ContentValues;
import android.database.Cursor;
import android.database.DatabaseErrorHandler;
import android.os.CancellationSignal;

import java.io.File;
import java.util.ArrayList;
import java.util.List;

public class SQLiteDatabase {
    public static final int OPEN_READWRITE = 0;
    public static final int OPEN_READONLY = 1;
    public static final int CREATE_IF_NECESSARY = 0x10000000;
    public static final int NO_LOCALIZED_COLLATORS = 0x00000010;
    public static final int CONFLICT_NONE = 0;
    public static final int CONFLICT_ROLLBACK = 1;
    public static final int CONFLICT_ABORT = 2;
    public static final int CONFLICT_FAIL = 3;
    public static final int CONFLICT_IGNORE = 4;
    public static final int CONFLICT_REPLACE = 5;
    public static final int ENABLE_WRITE_AHEAD_LOGGING = 0x20000000;

    private String path;
    private boolean transaction;
    private boolean successful;
    private boolean open = true;

    public interface CursorFactory {
        Cursor newCursor(SQLiteDatabase db, SQLiteCursorDriver masterQuery, String editTable,
                SQLiteQuery query);
    }

    protected SQLiteDatabase(String path) {
        this.path = path;
    }

    public static SQLiteDatabase openOrCreateDatabase(File file, CursorFactory factory) {
        return new SQLiteDatabase(file != null ? file.getPath() : null);
    }

    public static SQLiteDatabase openOrCreateDatabase(String path, CursorFactory factory) {
        return new SQLiteDatabase(path);
    }

    public static SQLiteDatabase openOrCreateDatabase(String path, CursorFactory factory,
            DatabaseErrorHandler errorHandler) {
        return new SQLiteDatabase(path);
    }

    public static SQLiteDatabase openDatabase(String path, CursorFactory factory, int flags) {
        return new SQLiteDatabase(path);
    }

    public static boolean deleteDatabase(File file) {
        if (file == null) {
            return false;
        }
        file.delete();
        return true;
    }

    public String getPath() {
        return path;
    }

    public boolean isOpen() {
        return open;
    }

    public boolean isReadOnly() {
        return false;
    }

    public boolean isWriteAheadLoggingEnabled() {
        return false;
    }

    public void setForeignKeyConstraintsEnabled(boolean enable) {}

    public void setWriteAheadLoggingEnabled(boolean enable) {}

    public boolean enableWriteAheadLogging() {
        return false;
    }

    public void close() {
        open = false;
    }

    public void beginTransaction() {
        transaction = true;
        successful = false;
    }

    public void beginTransactionNonExclusive() {
        beginTransaction();
    }

    public void beginTransactionWithListener(SQLiteTransactionListener listener) {
        beginTransaction();
    }

    public void setTransactionSuccessful() {
        successful = true;
    }

    public void endTransaction() {
        transaction = false;
        successful = false;
    }

    public boolean inTransaction() {
        return transaction;
    }

    public void execSQL(String sql) {}

    public void execSQL(String sql, Object[] bindArgs) {}

    public Cursor rawQuery(String sql, String[] selectionArgs) {
        return null;
    }

    public Cursor rawQuery(String sql, String[] selectionArgs, CancellationSignal cancellationSignal) {
        return null;
    }

    public Cursor rawQueryWithFactory(CursorFactory cursorFactory, String sql,
            String[] selectionArgs, String editTable) {
        return null;
    }

    public Cursor rawQueryWithFactory(CursorFactory cursorFactory, String sql,
            String[] selectionArgs, String editTable, CancellationSignal cancellationSignal) {
        return null;
    }

    public Cursor query(String table, String[] columns, String selection,
            String[] selectionArgs, String groupBy, String having, String orderBy) {
        return null;
    }

    public Cursor query(String table, String[] columns, String selection,
            String[] selectionArgs, String groupBy, String having, String orderBy, String limit) {
        return null;
    }

    public Cursor query(boolean distinct, String table, String[] columns, String selection,
            String[] selectionArgs, String groupBy, String having, String orderBy, String limit) {
        return null;
    }

    public Cursor query(String table, String[] columns, String selection,
            String[] selectionArgs, String groupBy, String having, String orderBy,
            String limit, CancellationSignal cancellationSignal) {
        return null;
    }

    public long insert(String table, String nullColumnHack, ContentValues values) {
        return 1L;
    }

    public long insertOrThrow(String table, String nullColumnHack, ContentValues values) {
        return 1L;
    }

    public long insertWithOnConflict(String table, String nullColumnHack, ContentValues initialValues,
            int conflictAlgorithm) {
        return 1L;
    }

    public long replace(String table, String nullColumnHack, ContentValues initialValues) {
        return 1L;
    }

    public long replaceOrThrow(String table, String nullColumnHack, ContentValues initialValues) {
        return 1L;
    }

    public int update(String table, ContentValues values, String whereClause, String[] whereArgs) {
        return 0;
    }

    public int updateWithOnConflict(String table, ContentValues values, String whereClause,
            String[] whereArgs, int conflictAlgorithm) {
        return 0;
    }

    public int delete(String table, String whereClause, String[] whereArgs) {
        return 0;
    }

    public SQLiteStatement compileStatement(String sql) {
        return new SQLiteStatement(this, sql);
    }

    public List getAttachedDbs() {
        return new ArrayList();
    }

    public void acquireReference() {}

    public void releaseReference() {}
}
