package android.app;

public class FragmentManager {
    public FragmentManager() {}

    public Fragment findFragmentByTag(String tag) {
        return null;
    }

    public Fragment findFragmentById(int id) {
        return null;
    }

    public FragmentTransaction beginTransaction() {
        return new FragmentTransaction(this);
    }

    public boolean isAdded() {
        return true;
    }

    public boolean executePendingTransactions() {
        return false;
    }

    public boolean isDestroyed() {
        return false;
    }

    public int getBackStackEntryCount() {
        return 0;
    }

    public void popBackStack() {}
}
