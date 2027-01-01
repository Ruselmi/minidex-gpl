package android.database;

public interface Cursor {
    int FIELD_TYPE_NULL = 0;
    int FIELD_TYPE_INTEGER = 1;
    int FIELD_TYPE_FLOAT = 2;
    int FIELD_TYPE_STRING = 3;
    int FIELD_TYPE_BLOB = 4;

    int getCount();

    int getPosition();

    boolean move(int offset);

    boolean moveToPosition(int position);

    boolean moveToFirst();

    boolean moveToLast();

    boolean moveToNext();

    boolean moveToPrevious();

    boolean isFirst();

    boolean isLast();

    boolean isBeforeFirst();

    boolean isAfterLast();

    boolean isClosed();

    void close();

    int getColumnCount();

    int getColumnIndex(String columnName);

    int getColumnIndexOrThrow(String columnName);

    String getColumnName(int columnIndex);

    String[] getColumnNames();

    String getString(int columnIndex);

    int getInt(int columnIndex);

    long getLong(int columnIndex);

    short getShort(int columnIndex);

    double getDouble(int columnIndex);

    float getFloat(int columnIndex);

    byte[] getBlob(int columnIndex);

    int getType(int columnIndex);

    boolean isNull(int columnIndex);

    int getColumnIndex(String columnName, int errorFormat);

    boolean requery();

    android.os.Bundle getExtras();

    void registerContentObserver(ContentObserver observer);

    void unregisterContentObserver(ContentObserver observer);

    void registerDataSetObserver(DataSetObserver observer);

    void unregisterDataSetObserver(DataSetObserver observer);
}
