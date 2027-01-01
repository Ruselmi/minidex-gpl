package android.database.sqlite;

public class SQLiteStatement extends SQLiteProgram {
    public SQLiteStatement(SQLiteDatabase db, String sql) {
        super(db, sql, null, null);
    }

    public SQLiteStatement(SQLiteDatabase db, String sql, Object[] bindArgs) {
        super(db, sql, bindArgs, null);
    }

    public void execute() {}

    public long executeInsert() {
        return 1L;
    }

    public int executeUpdateDelete() {
        return 0;
    }

    public long simpleQueryForLong() {
        return 0L;
    }

    public String simpleQueryForString() {
        return null;
    }

    public byte[] simpleQueryForBlobFileDescriptor() {
        return null;
    }
}
