package android.database.sqlite;

public abstract class SQLiteClosable {
    public SQLiteClosable() {}

    protected abstract void onAllReferencesReleased();

    public void acquireReference() {}

    public void releaseReference() {}

    public void releaseReferenceFromContainer() {}

    public void close() {
        onAllReferencesReleased();
    }
}
