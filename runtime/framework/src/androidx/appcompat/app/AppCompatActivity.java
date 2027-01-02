package androidx.appcompat.app;

import android.os.Bundle;
import android.view.View;

public class AppCompatActivity extends androidx.fragment.app.FragmentActivity {
    private AppCompatDelegate delegate;

    public AppCompatActivity() {
    }

    @Override
    public void onCreate(Bundle savedInstanceState) {
        getDelegate().onCreate(savedInstanceState);
        super.onCreate(savedInstanceState);
    }

    @Override
    public void onDestroy() {
        getDelegate().onDestroy();
        super.onDestroy();
    }

    public AppCompatDelegate getDelegate() {
        if (delegate == null) {
            delegate = AppCompatDelegate.create(this);
        }
        return delegate;
    }

    public ActionBar getSupportActionBar() {
        return getDelegate().getSupportActionBar();
    }

    public void setSupportActionBar(androidx.appcompat.widget.Toolbar toolbar) {
        getDelegate().setSupportActionBar(toolbar);
    }

    public boolean supportRequestWindowFeature(int featureId) {
        return requestWindowFeature(featureId);
    }

    public boolean onSupportNavigateUp() {
        return false;
    }

    public void onSupportContentChanged() {
    }

    @Override
    public void invalidateOptionsMenu() {
        getDelegate().invalidateOptionsMenu();
        super.invalidateOptionsMenu();
    }
}
