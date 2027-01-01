package android.database.sqlite;

import android.content.Context;
import android.database.DatabaseErrorHandler;

public abstract class SQLiteOpenHelper {
    private final Context context;
    private final String name;
    private final int version;
    private final SQLiteDatabase.CursorFactory factory;
    private SQLiteDatabase database;
    private boolean writeAheadLogging;

    public SQLiteOpenHelper(Context context, String name, SQLiteDatabase.CursorFactory factory, int version) {
        this(context, name, factory, version, null);
    }

    public SQLiteOpenHelper(Context context, String name, SQLiteDatabase.CursorFactory factory,
            int version, DatabaseErrorHandler errorHandler) {
        this.context = context;
        this.name = name;
        this.factory = factory;
        this.version = version;
    }

    public String getDatabaseName() {
        return name;
    }

    public SQLiteDatabase getWritableDatabase() {
        if (database == null) {
            database = SQLiteDatabase.openOrCreateDatabase(name, factory);
            onCreate(database);
            onUpgrade(database, 0, version);
        }
        return database;
    }

    public SQLiteDatabase getReadableDatabase() {
        return getWritableDatabase();
    }

    public void setWriteAheadLoggingEnabled(boolean enabled) {
        writeAheadLogging = enabled;
    }

    public synchronized void close() {
        if (database != null) {
            database.close();
            database = null;
        }
    }

    public void onConfigure(SQLiteDatabase db) {}

    public abstract void onCreate(SQLiteDatabase db);

    public abstract void onUpgrade(SQLiteDatabase db, int oldVersion, int newVersion);

    public void onDowngrade(SQLiteDatabase db, int oldVersion, int newVersion) {}

    public void onOpen(SQLiteDatabase db) {}
}
