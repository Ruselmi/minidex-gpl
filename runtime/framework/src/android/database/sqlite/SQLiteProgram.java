package android.database.sqlite;

public abstract class SQLiteProgram extends SQLiteClosable {
    protected final SQLiteDatabase database;
    private final String sql;
    private final Object[] bindArgs;

    public SQLiteProgram(SQLiteDatabase db, String sql, Object[] bindArgs, SQLiteDatabase.CursorFactory factory) {
        this.database = db;
        this.sql = sql;
        this.bindArgs = bindArgs;
    }

    public String getSql() {
        return sql;
    }

    public int getUniqueId() {
        return 1;
    }

    public void bindNull(int index) {}

    public void bindLong(int index, long value) {}

    public void bindDouble(int index, double value) {}

    public void bindString(int index, String value) {}

    public void bindBlob(int index, byte[] value) {}

    public void bindAllArgsAsStrings(String[] bindArgs) {}

    public void clearBindings() {}

    protected void onAllReferencesReleased() {}

    public void close() {}
}
