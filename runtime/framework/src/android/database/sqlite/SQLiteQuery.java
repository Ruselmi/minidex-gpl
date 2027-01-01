package android.database.sqlite;

public class SQLiteQuery extends SQLiteProgram {
    private final String sql;

    public SQLiteQuery(SQLiteDatabase db, String query, SQLiteDatabase.CursorFactory factory) {
        super(db, query, null, factory);
        this.sql = query;
    }

    public String toString() {
        return sql;
    }
}
