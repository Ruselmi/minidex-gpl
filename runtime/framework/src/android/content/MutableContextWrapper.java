package android.content;

public class MutableContextWrapper extends ContextWrapper {
    private Context mutableBase;

    public MutableContextWrapper(Context base) {
        super(base);
        this.mutableBase = base;
    }

    public void setBaseContext(Context base) {
        this.mutableBase = base;
        this.base = base;
    }

    @Override
    public Context getBaseContext() {
        return mutableBase != null ? mutableBase : super.getBaseContext();
    }
}
