package android.app;

import android.os.Bundle;
import android.view.View;

public class Fragment {
    private Activity activity;
    private Bundle arguments;
    private String tag;
    private int id;
    private Fragment parentFragment;
    private View view;
    private boolean added;

    public Fragment() {}

    public void onAttach(Activity activity) {
        this.activity = activity;
    }

    public void onAttach(android.content.Context context) {}

    public void onCreate(Bundle savedInstanceState) {}

    public View onCreateView(android.view.LayoutInflater inflater, android.view.ViewGroup container,
            Bundle savedInstanceState) {
        return null;
    }

    public void onViewCreated(View view, Bundle savedInstanceState) {}

    public void onActivityCreated(Bundle savedInstanceState) {}

    public void onStart() {}

    public void onResume() {}

    public void onPause() {}

    public void onStop() {}

    public void onDestroyView() {}

    public void onDestroy() {}

    public void onDetach() {}

    public void onSaveInstanceState(Bundle outState) {}

    public void onHiddenChanged(boolean hidden) {}

    public final Activity getActivity() {
        return activity;
    }

    public final Fragment getParentFragment() {
        return parentFragment;
    }

    public final Bundle getArguments() {
        return arguments;
    }

    public void setArguments(Bundle args) {
        this.arguments = args;
    }

    public final String getTag() {
        return tag;
    }

    public final int getId() {
        return id;
    }

    public View getView() {
        return view;
    }

    public boolean isAdded() {
        return added;
    }

    public boolean isDetached() {
        return false;
    }

    public boolean isHidden() {
        return false;
    }

    public boolean isVisible() {
        return added;
    }

    public boolean isResumed() {
        return false;
    }

    public void setRetainInstance(boolean retain) {}

    public void setHasOptionsMenu(boolean hasMenu) {}

    public android.content.Context getContext() {
        return activity;
    }

    public android.content.res.Resources getResources() {
        return activity != null ? activity.getResources() : new android.content.res.Resources();
    }

    public String getString(int resId) {
        return "";
    }

    public final String getString(int resId, Object... formatArgs) {
        return "";
    }

    public void startActivity(android.content.Intent intent) {}

    public void requestPermissions(String[] permissions, int requestCode) {}

    public String toString() {
        return "Fragment{" + (tag != null ? tag : "?") + "}";
    }
}
