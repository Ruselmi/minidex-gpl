package androidx.fragment.app;

import android.content.Context;
import android.content.Intent;
import android.content.res.Resources;
import android.os.Bundle;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import androidx.lifecycle.Lifecycle;
import androidx.lifecycle.LifecycleOwner;
import androidx.lifecycle.LifecycleRegistry;
import androidx.lifecycle.ViewModelStore;
import androidx.lifecycle.ViewModelStoreOwner;

public class Fragment implements LifecycleOwner, ViewModelStoreOwner {
    FragmentActivity mActivity;
    FragmentManager mFragmentManager;
    Bundle mArguments;
    String mTag;
    int mContainerId;
    Fragment mParentFragment;
    View mView;
    boolean mAdded;
    boolean mHidden;
    boolean mDetached;
    boolean mResumed;
    boolean mRetainInstance;
    String mWho = "android:fragment:" + System.identityHashCode(this);
    final LifecycleRegistry mLifecycleRegistry = new LifecycleRegistry(this);
    ViewModelStore mViewModelStore;

    public Fragment() {
    }

    public void onAttach(Context context) {
        if (context instanceof FragmentActivity) {
            mActivity = (FragmentActivity) context;
        }
    }

    public void onCreate(Bundle savedInstanceState) {
    }

    public View onCreateView(LayoutInflater inflater, ViewGroup container, Bundle savedInstanceState) {
        return null;
    }

    public void onViewCreated(View view, Bundle savedInstanceState) {
    }

    public void onActivityCreated(Bundle savedInstanceState) {
    }

    public void onStart() {
    }

    public void onResume() {
    }

    public void onPause() {
    }

    public void onStop() {
    }

    public void onDestroyView() {
    }

    public void onDestroy() {
    }

    public void onDetach() {
    }

    public void onSaveInstanceState(Bundle outState) {
    }

    public void onHiddenChanged(boolean hidden) {
    }

    public void onConfigurationChanged(android.content.res.Configuration newConfig) {
    }

    public void onLowMemory() {
    }

    public final FragmentActivity getActivity() {
        return mActivity;
    }

    public final Fragment getParentFragment() {
        return mParentFragment;
    }

    public final Bundle getArguments() {
        return mArguments;
    }

    public void setArguments(Bundle args) {
        mArguments = args;
    }

    public final String getTag() {
        return mTag;
    }

    public final int getId() {
        return mContainerId;
    }

    public View getView() {
        return mView;
    }

    public final FragmentManager getParentFragmentManager() {
        return mFragmentManager;
    }

    public final FragmentManager requireFragmentManager() {
        if (mFragmentManager == null) {
            throw new IllegalStateException("Fragment " + this + " not associated with a fragment manager.");
        }
        return mFragmentManager;
    }

    public final FragmentManager getChildFragmentManager() {
        return requireFragmentManager();
    }

    public boolean isAdded() {
        return mAdded;
    }

    public boolean isDetached() {
        return mDetached;
    }

    public boolean isHidden() {
        return mHidden;
    }

    public boolean isVisible() {
        return mAdded && !mHidden;
    }

    public boolean isResumed() {
        return mResumed;
    }

    public boolean isRemoving() {
        return !mAdded && mDetached;
    }

    public boolean isInLayout() {
        return false;
    }

    public boolean isStateSaved() {
        return false;
    }

    public void setRetainInstance(boolean retain) {
        mRetainInstance = retain;
    }

    public final boolean getRetainInstance() {
        return mRetainInstance;
    }

    public void setHasOptionsMenu(boolean hasMenu) {
    }

    public void setMenuVisibility(boolean menuVisible) {
    }

    public void setUserVisibleHint(boolean isVisibleToUser) {
    }

    public boolean getUserVisibleHint() {
        return true;
    }

    @Override
    public Lifecycle getLifecycle() {
        return mLifecycleRegistry;
    }

    public LifecycleOwner getViewLifecycleOwner() {
        return this;
    }

    @Override
    public ViewModelStore getViewModelStore() {
        if (mViewModelStore == null) {
            mViewModelStore = new ViewModelStore();
        }
        return mViewModelStore;
    }

    public Context getContext() {
        return mActivity;
    }

    public final Context requireContext() {
        Context context = getContext();
        if (context == null) {
            throw new IllegalStateException("Fragment " + this + " not attached to a context.");
        }
        return context;
    }

    public final FragmentActivity requireActivity() {
        FragmentActivity activity = getActivity();
        if (activity == null) {
            throw new IllegalStateException("Fragment " + this + " not attached to an activity.");
        }
        return activity;
    }

    public final View requireView() {
        if (mView == null) {
            throw new IllegalStateException(
                    "Fragment " + this + " did not return a View from onCreateView() or this was called before onCreateView().");
        }
        return mView;
    }

    public Resources getResources() {
        return mActivity != null ? mActivity.getResources() : new Resources();
    }

    public String getString(int resId) {
        return mActivity != null ? mActivity.getString(resId) : "";
    }

    public final String getString(int resId, Object... formatArgs) {
        return mActivity != null ? mActivity.getString(resId, formatArgs) : "";
    }

    public CharSequence getText(int resId) {
        return mActivity != null ? mActivity.getText(resId) : "";
    }

    public void startActivity(Intent intent) {
        if (mActivity != null) {
            mActivity.startActivity(intent);
        }
    }

    public void startActivity(Intent intent, Bundle options) {
        if (mActivity != null) {
            mActivity.startActivity(intent, options);
        }
    }

    public void startActivityForResult(Intent intent, int requestCode) {
        if (mActivity != null) {
            mActivity.startActivityForResult(intent, requestCode);
        }
    }

    public void requestPermissions(String[] permissions, int requestCode) {
        if (mActivity != null) {
            mActivity.requestPermissions(permissions, requestCode);
        }
    }

    @Override
    public String toString() {
        return "Fragment{" + (mTag != null ? mTag : mWho) + "}";
    }
}
