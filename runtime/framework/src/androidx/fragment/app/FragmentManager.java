package androidx.fragment.app;

import android.view.View;
import android.view.ViewGroup;
import java.util.ArrayList;
import java.util.List;

public class FragmentManager {
    public interface OnBackStackChangedListener {
        void onBackStackChanged();
    }

    public interface BackStackEntry {
        String getName();

        int getId();
    }

    public static abstract class FragmentLifecycleCallbacks {
        public void onFragmentPreAttached(FragmentManager fm, Fragment f, android.content.Context context) {
        }

        public void onFragmentAttached(FragmentManager fm, Fragment f, android.content.Context context) {
        }

        public void onFragmentCreated(FragmentManager fm, Fragment f, android.os.Bundle savedInstanceState) {
        }

        public void onFragmentViewCreated(FragmentManager fm, Fragment f, View v, android.os.Bundle savedInstanceState) {
        }

        public void onFragmentStarted(FragmentManager fm, Fragment f) {
        }

        public void onFragmentResumed(FragmentManager fm, Fragment f) {
        }

        public void onFragmentPaused(FragmentManager fm, Fragment f) {
        }

        public void onFragmentStopped(FragmentManager fm, Fragment f) {
        }

        public void onFragmentViewDestroyed(FragmentManager fm, Fragment f) {
        }

        public void onFragmentDestroyed(FragmentManager fm, Fragment f) {
        }

        public void onFragmentDetached(FragmentManager fm, Fragment f) {
        }
    }

    private static final class BackStackRecord {
        final String name;
        final ArrayList<FragmentTransaction.Op> ops;

        BackStackRecord(String name, ArrayList<FragmentTransaction.Op> ops) {
            this.name = name;
            this.ops = ops;
        }
    }

    private final FragmentActivity mActivity;
    private final ArrayList<Fragment> mFragments = new ArrayList<Fragment>();
    private final ArrayList<BackStackRecord> mBackStack = new ArrayList<BackStackRecord>();
    private final ArrayList<OnBackStackChangedListener> mBackStackListeners =
            new ArrayList<OnBackStackChangedListener>();
    private boolean mDestroyed;

    FragmentManager(FragmentActivity activity) {
        mActivity = activity;
    }

    public FragmentTransaction beginTransaction() {
        return new FragmentTransaction(this);
    }

    public Fragment findFragmentById(int id) {
        for (int i = mFragments.size() - 1; i >= 0; i--) {
            Fragment fragment = mFragments.get(i);
            if (fragment.mContainerId == id) {
                return fragment;
            }
        }
        return null;
    }

    public Fragment findFragmentByTag(String tag) {
        if (tag == null) {
            return null;
        }
        for (int i = mFragments.size() - 1; i >= 0; i--) {
            Fragment fragment = mFragments.get(i);
            if (tag.equals(fragment.mTag)) {
                return fragment;
            }
        }
        return null;
    }

    public boolean executePendingTransactions() {
        return false;
    }

    public boolean isDestroyed() {
        return mDestroyed;
    }

    public boolean isStateSaved() {
        return false;
    }

    public int getBackStackEntryCount() {
        return mBackStack.size();
    }

    public BackStackEntry getBackStackEntryAt(int index) {
        final BackStackRecord record = mBackStack.get(index);
        return new BackStackEntry() {
            @Override
            public String getName() {
                return record.name;
            }

            @Override
            public int getId() {
                return 0;
            }
        };
    }

    public void popBackStack() {
        popBackStackImmediate();
    }

    public boolean popBackStackImmediate() {
        if (mBackStack.isEmpty()) {
            return false;
        }
        BackStackRecord record = mBackStack.remove(mBackStack.size() - 1);
        for (int i = record.ops.size() - 1; i >= 0; i--) {
            FragmentTransaction.Op op = record.ops.get(i);
            switch (op.type) {
                case FragmentTransaction.OP_ADD:
                    removeFragment(op.fragment);
                    break;
                case FragmentTransaction.OP_REPLACE:
                    removeFragment(op.fragment);
                    for (int j = op.removed.size() - 1; j >= 0; j--) {
                        Fragment old = op.removed.get(j);
                        addFragment(op.containerId, old, old.mTag);
                    }
                    break;
                case FragmentTransaction.OP_REMOVE:
                    addFragment(op.containerId, op.fragment, op.tag);
                    break;
                case FragmentTransaction.OP_HIDE:
                    showFragment(op.fragment);
                    break;
                case FragmentTransaction.OP_SHOW:
                    hideFragment(op.fragment);
                    break;
                default:
                    break;
            }
        }
        notifyBackStackChanged();
        return true;
    }

    public void addOnBackStackChangedListener(OnBackStackChangedListener listener) {
        if (listener != null && !mBackStackListeners.contains(listener)) {
            mBackStackListeners.add(listener);
        }
    }

    public void removeOnBackStackChangedListener(OnBackStackChangedListener listener) {
        mBackStackListeners.remove(listener);
    }

    public List<Fragment> getFragments() {
        return new ArrayList<Fragment>(mFragments);
    }

    public Fragment getPrimaryNavigationFragment() {
        return null;
    }

    public void setPrimaryNavigationFragment(Fragment fragment) {
    }

    public void registerFragmentLifecycleCallbacks(FragmentLifecycleCallbacks cb, boolean recursive) {
    }

    public void unregisterFragmentLifecycleCallbacks(FragmentLifecycleCallbacks cb) {
    }

    public int getFragmentCount() {
        return mFragments.size();
    }

    void commit(FragmentTransaction transaction, boolean allowStateLoss) {
        if (mDestroyed) {
            return;
        }
        for (int i = 0; i < transaction.mOps.size(); i++) {
            FragmentTransaction.Op op = transaction.mOps.get(i);
            switch (op.type) {
                case FragmentTransaction.OP_ADD:
                    addFragment(op.containerId, op.fragment, op.tag);
                    break;
                case FragmentTransaction.OP_REPLACE:
                    removeFragmentsInContainer(op.containerId, op.removed);
                    addFragment(op.containerId, op.fragment, op.tag);
                    break;
                case FragmentTransaction.OP_REMOVE:
                    op.containerId = op.fragment.mContainerId;
                    op.tag = op.fragment.mTag;
                    removeFragment(op.fragment);
                    break;
                case FragmentTransaction.OP_HIDE:
                    hideFragment(op.fragment);
                    break;
                case FragmentTransaction.OP_SHOW:
                    showFragment(op.fragment);
                    break;
                default:
                    break;
            }
        }
        if (transaction.mAddToBackStack) {
            mBackStack.add(new BackStackRecord(transaction.mName, new ArrayList<FragmentTransaction.Op>(transaction.mOps)));
            notifyBackStackChanged();
        }
        for (int i = 0; i < transaction.mCommitRunnables.size(); i++) {
            transaction.mCommitRunnables.get(i).run();
        }
    }

    private void notifyBackStackChanged() {
        for (int i = mBackStackListeners.size() - 1; i >= 0; i--) {
            mBackStackListeners.get(i).onBackStackChanged();
        }
    }

    private void removeFragmentsInContainer(int containerId, ArrayList<Fragment> removed) {
        for (int i = mFragments.size() - 1; i >= 0; i--) {
            Fragment fragment = mFragments.get(i);
            if (fragment.mContainerId == containerId) {
                removed.add(fragment);
                removeFragment(fragment);
            }
        }
    }

    void addFragment(int containerId, Fragment fragment, String tag) {
        if (fragment == null || fragment.mAdded || mFragments.contains(fragment)) {
            return;
        }
        fragment.mActivity = mActivity;
        fragment.mFragmentManager = this;
        fragment.mContainerId = containerId;
        fragment.mTag = tag;
        fragment.mAdded = true;
        fragment.mDetached = false;
        mFragments.add(fragment);
        fragment.onAttach((android.content.Context) mActivity);
        fragment.mLifecycleRegistry.handleLifecycleEvent(androidx.lifecycle.Lifecycle.Event.ON_CREATE);
        fragment.onCreate(null);
        ViewGroup container = findContainer(containerId);
        View view = fragment.onCreateView(mActivity.getLayoutInflater(), container, null);
        fragment.mView = view;
        if (view != null && container != null) {
            container.addView(view);
        }
        fragment.onViewCreated(view, null);
        fragment.mLifecycleRegistry.handleLifecycleEvent(androidx.lifecycle.Lifecycle.Event.ON_START);
        fragment.onStart();
        fragment.mLifecycleRegistry.handleLifecycleEvent(androidx.lifecycle.Lifecycle.Event.ON_RESUME);
        fragment.onResume();
        fragment.mResumed = true;
    }

    void removeFragment(Fragment fragment) {
        if (fragment == null || !mFragments.contains(fragment)) {
            return;
        }
        if (fragment.mResumed) {
            fragment.onPause();
            fragment.mLifecycleRegistry.handleLifecycleEvent(androidx.lifecycle.Lifecycle.Event.ON_PAUSE);
            fragment.mResumed = false;
        }
        fragment.onStop();
        fragment.mLifecycleRegistry.handleLifecycleEvent(androidx.lifecycle.Lifecycle.Event.ON_STOP);
        fragment.onDestroyView();
        if (fragment.mView != null) {
            android.view.ViewParent parent = fragment.mView.getParent();
            if (parent instanceof ViewGroup) {
                ((ViewGroup) parent).removeView(fragment.mView);
            }
            fragment.mView = null;
        }
        fragment.onDestroy();
        fragment.mLifecycleRegistry.handleLifecycleEvent(androidx.lifecycle.Lifecycle.Event.ON_DESTROY);
        fragment.onDetach();
        mFragments.remove(fragment);
        fragment.mAdded = false;
        fragment.mDetached = true;
        fragment.mActivity = null;
        fragment.mFragmentManager = null;
    }

    void hideFragment(Fragment fragment) {
        if (fragment == null) {
            return;
        }
        fragment.mHidden = true;
        if (fragment.mView != null) {
            fragment.mView.setVisibility(View.GONE);
        }
        fragment.onHiddenChanged(true);
    }

    void showFragment(Fragment fragment) {
        if (fragment == null) {
            return;
        }
        fragment.mHidden = false;
        if (fragment.mView != null) {
            fragment.mView.setVisibility(View.VISIBLE);
        }
        fragment.onHiddenChanged(false);
    }

    private ViewGroup findContainer(int containerId) {
        if (containerId == 0 || mActivity == null) {
            return null;
        }
        View view = mActivity.findViewById(containerId);
        if (view instanceof ViewGroup) {
            return (ViewGroup) view;
        }
        return null;
    }

    void dispatchDestroy() {
        mDestroyed = true;
        for (int i = mFragments.size() - 1; i >= 0; i--) {
            removeFragment(mFragments.get(i));
        }
        mBackStack.clear();
    }
}
