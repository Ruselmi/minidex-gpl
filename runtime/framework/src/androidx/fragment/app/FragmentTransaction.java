package androidx.fragment.app;

import java.util.ArrayList;

public class FragmentTransaction {
    static final int OP_ADD = 1;
    static final int OP_REPLACE = 2;
    static final int OP_REMOVE = 3;
    static final int OP_HIDE = 4;
    static final int OP_SHOW = 5;

    static final class Op {
        int type;
        int containerId;
        Fragment fragment;
        String tag;
        final ArrayList<Fragment> removed = new ArrayList<Fragment>();
    }

    final FragmentManager mManager;
    final ArrayList<Op> mOps = new ArrayList<Op>();
    final ArrayList<Runnable> mCommitRunnables = new ArrayList<Runnable>();
    boolean mAddToBackStack;
    String mName;
    boolean mReorderingAllowed;
    boolean mCommitted;

    FragmentTransaction(FragmentManager manager) {
        mManager = manager;
    }

    private Op addOp(int type, int containerId, Fragment fragment, String tag) {
        if (fragment == null) {
            throw new IllegalArgumentException("fragment cannot be null");
        }
        Op op = new Op();
        op.type = type;
        op.containerId = containerId;
        op.fragment = fragment;
        op.tag = tag;
        mOps.add(op);
        return op;
    }

    public FragmentTransaction add(Fragment fragment, String tag) {
        return add(0, fragment, tag);
    }

    public FragmentTransaction add(int containerViewId, Fragment fragment) {
        return add(containerViewId, fragment, null);
    }

    public FragmentTransaction add(int containerViewId, Fragment fragment, String tag) {
        addOp(OP_ADD, containerViewId, fragment, tag);
        return this;
    }

    public FragmentTransaction replace(int containerViewId, Fragment fragment) {
        return replace(containerViewId, fragment, null);
    }

    public FragmentTransaction replace(int containerViewId, Fragment fragment, String tag) {
        addOp(OP_REPLACE, containerViewId, fragment, tag);
        return this;
    }

    public FragmentTransaction remove(Fragment fragment) {
        addOp(OP_REMOVE, 0, fragment, null);
        return this;
    }

    public FragmentTransaction hide(Fragment fragment) {
        addOp(OP_HIDE, 0, fragment, null);
        return this;
    }

    public FragmentTransaction show(Fragment fragment) {
        addOp(OP_SHOW, 0, fragment, null);
        return this;
    }

    public FragmentTransaction detach(Fragment fragment) {
        return remove(fragment);
    }

    public FragmentTransaction attach(Fragment fragment) {
        return this;
    }

    public FragmentTransaction addToBackStack(String name) {
        mAddToBackStack = true;
        mName = name;
        return this;
    }

    public FragmentTransaction setCustomAnimations(int enter, int exit) {
        return this;
    }

    public FragmentTransaction setCustomAnimations(int enter, int exit, int popEnter, int popExit) {
        return this;
    }

    public FragmentTransaction setTransition(int transition) {
        return this;
    }

    public FragmentTransaction setReorderingAllowed(boolean reorderingAllowed) {
        mReorderingAllowed = reorderingAllowed;
        return this;
    }

    public FragmentTransaction runOnCommit(Runnable runnable) {
        if (runnable != null) {
            mCommitRunnables.add(runnable);
        }
        return this;
    }

    public boolean isEmpty() {
        return mOps.isEmpty();
    }

    public int commit() {
        commitInternal(true);
        return 0;
    }

    public int commitAllowingStateLoss() {
        commitInternal(true);
        return 0;
    }

    public void commitNow() {
        commitInternal(false);
    }

    public void commitNowAllowingStateLoss() {
        commitInternal(false);
    }

    private void commitInternal(boolean allowStateLoss) {
        if (mCommitted) {
            return;
        }
        mCommitted = true;
        if (mManager != null) {
            mManager.commit(this, allowStateLoss);
        }
    }
}
