package android.database.sqlite;

import android.database.Cursor;
import android.os.Bundle;

public class SQLiteCursor extends SQLiteClosable implements Cursor {
    private final SQLiteCursorDriver driver;
    private final String editTable;
    private final SQLiteQuery query;
    private int position = -1;
    private boolean closed = false;

    public SQLiteCursor(SQLiteCursorDriver driver, String editTable, SQLiteQuery query) {
        this.driver = driver;
        this.editTable = editTable;
        this.query = query;
    }

    public SQLiteCursor(SQLiteDatabase db, SQLiteCursorDriver driver, String editTable, SQLiteQuery query) {
        this(driver, editTable, query);
    }

    public SQLiteDatabase getDatabase() {
        return query != null ? null : null;
    }

    public String getColumnName(int columnIndex) {
        return null;
    }

    public int getColumnIndex(String columnName) {
        return -1;
    }

    public int getColumnIndexOrThrow(String columnName) {
        return -1;
    }

    public String[] getColumnNames() {
        return new String[0];
    }

    public int getCount() {
        return 0;
    }

    public int getPosition() {
        return position;
    }

    public boolean move(int offset) {
        return moveToPosition(position + offset);
    }

    public boolean moveToPosition(int position) {
        this.position = position;
        return false;
    }

    public boolean moveToFirst() {
        return moveToPosition(0);
    }

    public boolean moveToLast() {
        return false;
    }

    public boolean moveToNext() {
        return false;
    }

    public boolean moveToPrevious() {
        return false;
    }

    public boolean isFirst() {
        return false;
    }

    public boolean isLast() {
        return false;
    }

    public boolean isBeforeFirst() {
        return false;
    }

    public boolean isAfterLast() {
        return false;
    }

    public boolean isClosed() {
        return closed;
    }

    public boolean requery() {
        return false;
    }

    public void close() {
        closed = true;
    }

    public boolean isNull(int columnIndex) {
        return true;
    }

    public int getType(int columnIndex) {
        return FIELD_TYPE_NULL;
    }

    public String getString(int columnIndex) {
        return null;
    }

    public int getInt(int columnIndex) {
        return 0;
    }

    public long getLong(int columnIndex) {
        return 0L;
    }

    public short getShort(int columnIndex) {
        return 0;
    }

    public double getDouble(int columnIndex) {
        return 0.0d;
    }

    public float getFloat(int columnIndex) {
        return 0.0f;
    }

    public byte[] getBlob(int columnIndex) {
        return null;
    }

    public int getColumnCount() {
        return 0;
    }

    public int getColumnIndex(String columnName, int errorFormat) {
        return -1;
    }

    public Bundle getExtras() {
        return new Bundle();
    }

    public void registerContentObserver(android.database.ContentObserver observer) {}

    public void unregisterContentObserver(android.database.ContentObserver observer) {}

    public void registerDataSetObserver(android.database.DataSetObserver observer) {}

    public void unregisterDataSetObserver(android.database.DataSetObserver observer) {}

    protected void onAllReferencesReleased() {
        closed = true;
    }
}
