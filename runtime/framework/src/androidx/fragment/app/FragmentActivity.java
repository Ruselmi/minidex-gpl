package androidx.fragment.app;

import android.os.Bundle;
import androidx.activity.ComponentActivity;
import androidx.activity.OnBackPressedCallback;

public class FragmentActivity extends ComponentActivity {
    final FragmentManager mFragmentManager;

    public FragmentActivity() {
        mFragmentManager = new FragmentManager(this);
        getOnBackPressedDispatcher().addCallback(new OnBackPressedCallback(true) {
            @Override
            public void handleOnBackPressed() {
                if (!mFragmentManager.popBackStackImmediate()) {
                    setEnabled(false);
                    getOnBackPressedDispatcher().onBackPressed();
                    setEnabled(true);
                }
            }
        });
    }

    public FragmentManager getSupportFragmentManager() {
        return mFragmentManager;
    }

    @Override
    public void onBackPressed() {
        getOnBackPressedDispatcher().onBackPressed();
    }

    @Override
    public void onDestroy() {
        mFragmentManager.dispatchDestroy();
        super.onDestroy();
    }
}
