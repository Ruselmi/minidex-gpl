import android.os.Bundle;
import android.view.View;
import android.view.ViewGroup;
import android.widget.FrameLayout;
import androidx.activity.ComponentActivity;
import androidx.activity.OnBackPressedCallback;
import androidx.activity.OnBackPressedDispatcher;
import androidx.annotation.NonNull;
import androidx.annotation.Nullable;
import androidx.appcompat.app.ActionBar;
import androidx.appcompat.app.AppCompatActivity;
import androidx.appcompat.app.AppCompatDelegate;
import androidx.compose.runtime.Composable;
import androidx.compose.runtime.Composer;
import androidx.compose.runtime.ComposerKt;
import androidx.compose.runtime.MutableState;
import androidx.compose.runtime.RuntimeKt;
import androidx.compose.runtime.SnapshotStateKt;
import androidx.compose.runtime.State;
import androidx.core.app.ActivityCompat;
import androidx.core.view.InsetsCompat;
import androidx.core.view.ViewCompat;
import androidx.core.view.WindowCompat;
import androidx.core.view.WindowInsetsCompat;
import androidx.core.view.WindowInsetsControllerCompat;
import androidx.fragment.app.Fragment;
import androidx.fragment.app.FragmentManager;
import androidx.fragment.app.FragmentTransaction;
import androidx.lifecycle.Lifecycle;
import androidx.lifecycle.MutableLiveData;
import androidx.lifecycle.Observer;
import androidx.lifecycle.ViewModel;
import androidx.lifecycle.ViewModelProvider;
import java.util.function.Supplier;

public class AndroidxCompat {
    public static class CounterViewModel extends ViewModel {
        int count;
        boolean cleared;

        void inc() {
            count++;
        }

        @Override
        protected void onCleared() {
            cleared = true;
        }
    }

    static class HostActivity extends AppCompatActivity {
        final StringBuilder log = new StringBuilder();

        @Override
        public void onCreate(Bundle savedInstanceState) {
            super.onCreate(savedInstanceState);
            log.append("create");
        }

        @Override
        public void onStart() {
            super.onStart();
            log.append(",start");
        }

        @Override
        public void onResume() {
            super.onResume();
            log.append(",resume");
        }
    }

    static class DemoFragment extends Fragment {
        boolean createdView;
        boolean resumed;
        boolean destroyed;

        @Override
        public View onCreateView(android.view.LayoutInflater inflater, ViewGroup container, Bundle savedInstanceState) {
            createdView = true;
            android.widget.TextView tv = new android.widget.TextView(getContext());
            tv.setText("frag-view");
            return tv;
        }

        @Override
        public void onResume() {
            super.onResume();
            resumed = true;
        }

        @Override
        public void onDestroyView() {
            super.onDestroyView();
            destroyed = true;
        }
    }

    @NonNull
    static String greet(@Nullable String name) {
        return "hi " + name;
    }

    @Composable
    static String composeLabel(@NonNull String value, @Nullable String suffix) {
        return value + (suffix == null ? "" : suffix);
    }

    static boolean resolves(String name) {
        try {
            Class.forName(name);
            return true;
        } catch (Throwable t) {
            return false;
        }
    }

    public static void main(String[] args) {
        String[] names = {
            "androidx.appcompat.app.AppCompatActivity",
            "androidx.appcompat.app.AppCompatDelegate",
            "androidx.fragment.app.FragmentActivity",
            "androidx.fragment.app.FragmentManager",
            "androidx.fragment.app.Fragment",
            "androidx.fragment.app.FragmentTransaction",
            "androidx.lifecycle.ViewModel",
            "androidx.lifecycle.ViewModelProvider",
            "androidx.lifecycle.LiveData",
            "androidx.lifecycle.MutableLiveData",
            "androidx.lifecycle.Observer",
            "androidx.annotation.NonNull",
            "androidx.annotation.Nullable",
            "androidx.core.app.ActivityCompat",
            "androidx.core.app.ContextCompat",
            "androidx.core.content.ContextCompat",
            "androidx.core.app.NotificationCompat",
            "androidx.core.view.ViewCompat",
            "androidx.core.view.WindowCompat",
            "androidx.core.view.InsetsCompat",
            "androidx.core.view.WindowInsetsCompat",
            "androidx.compose.runtime.Composer",
            "androidx.compose.runtime.State",
            "androidx.compose.runtime.MutableState",
            "androidx.compose.runtime.Composable",
            "androidx.compose.runtime.SnapshotStateKt",
            "androidx.compose.runtime.ComposerKt",
            "androidx.compose.material.Text",
            "androidx.compose.material.Button",
            "androidx.compose.material.Surface",
            "androidx.compose.material.Column",
            "androidx.compose.material.Row",
            "androidx.activity.ComponentActivity",
            "androidx.activity.OnBackPressedDispatcher"
        };
        int resolved = 0;
        for (int i = 0; i < names.length; i++) {
            if (resolves(names[i])) {
                resolved++;
            }
        }
        System.out.println("resolve:" + resolved + "/" + names.length);
        System.out.println(greet("capy"));
        System.out.println(composeLabel("c", "!"));

        HostActivity act = new HostActivity();
        System.out.println(act.getLifecycle().getCurrentState());
        act.onCreate(new Bundle());
        act.onStart();
        act.onResume();
        System.out.println(act.log.toString());
        System.out.println(act.getLifecycle().getCurrentState());

        act.setTitle("Main");
        System.out.println(act.getTitle());
        ActionBar bar = act.getSupportActionBar();
        bar.setTitle("BarTitle");
        System.out.println(act.getSupportActionBar().getTitle() + ":" + bar.isShowing());
        bar.hide();
        System.out.println(bar.isShowing());
        bar.show();
        androidx.appcompat.widget.Toolbar toolbar = new androidx.appcompat.widget.Toolbar(act);
        toolbar.setTitle("TB");
        act.setSupportActionBar(toolbar);
        System.out.println(act.getSupportActionBar().getTitle());
        AppCompatDelegate.setDefaultNightMode(AppCompatDelegate.MODE_NIGHT_YES);
        System.out.println(AppCompatDelegate.getDefaultNightMode());
        System.out.println(act.getDelegate() == act.getDelegate());

        FrameLayout root = new FrameLayout(act);
        root.setId(100);
        act.setContentView(root);
        FragmentManager fm = act.getSupportFragmentManager();
        DemoFragment frag = new DemoFragment();
        FragmentTransaction ft = fm.beginTransaction();
        ft.replace(100, frag, "demo");
        ft.addToBackStack("demo-back");
        ft.commit();
        System.out.println(fm.findFragmentByTag("demo") == frag);
        System.out.println(frag.isAdded() + ":" + frag.isResumed() + ":" + frag.createdView + ":" + frag.resumed);
        System.out.println(frag.getActivity() == act);
        System.out.println(root.getChildCount() + ":" + (frag.getView() == root.getChildAt(0)));
        System.out.println(fm.getBackStackEntryCount() + ":" + (fm.findFragmentById(100) == frag));
        fm.beginTransaction().hide(frag).commit();
        System.out.println(frag.isHidden() + ":" + frag.getView().getVisibility());
        fm.beginTransaction().show(frag).commit();
        System.out.println(frag.isHidden() + ":" + frag.getView().getVisibility());

        act.onBackPressed();
        System.out.println(fm.getBackStackEntryCount() + ":" + (fm.findFragmentByTag("demo") == null));
        System.out.println(frag.isAdded() + ":" + frag.destroyed);

        final int[] backs = {0};
        OnBackPressedCallback cb = new OnBackPressedCallback(true) {
            @Override
            public void handleOnBackPressed() {
                backs[0]++;
                if (backs[0] == 2) {
                    setEnabled(false);
                }
            }
        };
        OnBackPressedDispatcher dispatcher = act.getOnBackPressedDispatcher();
        dispatcher.addCallback(cb);
        dispatcher.onBackPressed();
        dispatcher.onBackPressed();
        dispatcher.onBackPressed();
        System.out.println(backs[0] + ":" + dispatcher.hasEnabledCallbacks());

        CounterViewModel vm = new ViewModelProvider(act).get(CounterViewModel.class);
        vm.inc();
        vm.inc();
        CounterViewModel vm2 = new ViewModelProvider(act).get(CounterViewModel.class);
        System.out.println((vm == vm2) + ":" + vm.count);
        CounterViewModel custom = new ViewModelProvider(act, new ViewModelProvider.Factory() {
            @Override
            public <T extends ViewModel> T create(Class<T> modelClass) {
                return (T) new CounterViewModel();
            }
        }).get("custom", CounterViewModel.class);
        System.out.println(custom == vm);

        MutableLiveData<String> live = new MutableLiveData<String>("init");
        final StringBuilder seen = new StringBuilder();
        Observer<String> obs = new Observer<String>() {
            @Override
            public void onChanged(String value) {
                if (seen.length() > 0) {
                    seen.append(",");
                }
                seen.append(value);
            }
        };
        System.out.println(live.getValue());
        live.observeForever(obs);
        live.setValue("a");
        live.postValue("b");
        live.removeObserver(obs);
        live.setValue("c");
        System.out.println(seen.toString() + ":" + live.hasObservers() + ":" + live.hasActiveObservers());

        final StringBuilder seen2 = new StringBuilder();
        Observer<Integer> intObserver = new Observer<Integer>() {
            @Override
            public void onChanged(Integer value) {
                if (seen2.length() > 0) {
                    seen2.append(",");
                }
                seen2.append(value);
            }
        };
        MutableLiveData<Integer> live2 = new MutableLiveData<Integer>();
        live2.observe(act, intObserver);
        System.out.println(live2.hasActiveObservers());
        live2.setValue(1);
        live2.setValue(2);
        act.onStop();
        System.out.println(live2.hasActiveObservers());
        live2.setValue(3);
        act.onStart();
        System.out.println(seen2.toString());

        System.out.println(ActivityCompat.shouldShowRequestPermissionRationale(act, "x"));
        System.out.println(androidx.core.content.ContextCompat.getColor(act, 1));
        System.out.println(androidx.core.app.ContextCompat.getColor(act, 2));

        View v = new View(act);
        ViewCompat.setPadding(v, 5, 6, 7, 8);
        System.out.println(v.getPaddingLeft() + "," + v.getPaddingTop() + "," + v.getPaddingRight() + "," + v.getPaddingBottom());
        ViewCompat.setAlpha(v, 0.5f);
        System.out.println(ViewCompat.getAlpha(v));
        ViewCompat.setElevation(v, 4f);
        System.out.println(ViewCompat.getElevation(v));
        ViewCompat.setLayoutDirection(v, ViewCompat.LAYOUT_DIRECTION_RTL);
        System.out.println(ViewCompat.getLayoutDirection(v));
        System.out.println(ViewCompat.isAttachedToWindow(v));
        final WindowInsetsCompat[] got = new WindowInsetsCompat[1];
        ViewCompat.setOnApplyWindowInsetsListener(v, new androidx.core.view.OnApplyWindowInsetsListener() {
            @Override
            public WindowInsetsCompat onApplyWindowInsets(View view, WindowInsetsCompat insets) {
                got[0] = insets;
                return insets.replaceSystemWindowInsets(1, 2, 3, 4);
            }
        });
        WindowInsetsCompat ins = new WindowInsetsCompat(new android.view.WindowInsets(10, 20, 30, 40));
        System.out.println(ins.getSystemWindowInsetLeft() + "," + ins.getSystemWindowInsetTop()
                + "," + ins.getSystemWindowInsetRight() + "," + ins.getSystemWindowInsetBottom());
        android.view.WindowInsets insetResult = v.onApplyWindowInsets(ins.toWindowInsets());
        System.out.println(insetResult.getSystemWindowInsetLeft() + "," + insetResult.getSystemWindowInsetTop()
                + "," + insetResult.getSystemWindowInsetRight() + "," + insetResult.getSystemWindowInsetBottom());
        System.out.println(got[0].getSystemWindowInsetBottom());
        androidx.core.graphics.Insets gi = ins.getInsets(0);
        System.out.println(gi.left + "," + gi.top + "," + gi.right + "," + gi.bottom);
        InsetsCompat ic = InsetsCompat.of(5, 6, 7, 8);
        System.out.println(ic.left + ":" + ic.bottom + ":" + ic.equals(InsetsCompat.of(5, 6, 7, 8)));
        System.out.println(WindowInsetsCompat.toWindowInsetsCompat(new android.view.WindowInsets(1, 2, 3, 4)).getSystemWindowInsetRight());
        WindowCompat.setDecorFitsSystemWindows(act.getWindow(), false);
        WindowInsetsControllerCompat controller = WindowCompat.getInsetsController(act.getWindow(), v);
        controller.setAppearanceLightStatusBars(true);
        System.out.println(controller.isAppearanceLightStatusBars());
        controller.hide(1);
        controller.show(1);

        androidx.compose.material.Text text = new androidx.compose.material.Text(act, "hello");
        System.out.println(text.getText());
        androidx.compose.material.Button button = new androidx.compose.material.Button(act, "Click");
        System.out.println(button.getText());
        androidx.compose.material.Surface surface = new androidx.compose.material.Surface(act);
        androidx.compose.material.Column column = new androidx.compose.material.Column(act);
        androidx.compose.material.Row row = new androidx.compose.material.Row(act);
        column.addView(button);
        surface.addView(column);
        System.out.println(column.getOrientation() + ":" + row.getOrientation() + ":"
                + surface.getChildCount() + ":" + column.getChildCount());
        androidx.compose.foundation.layout.Column foundationColumn = new androidx.compose.foundation.layout.Column(act);
        System.out.println(foundationColumn.getOrientation());

        MutableState<String> state = SnapshotStateKt.mutableStateOf("a");
        State<String> stateView = state;
        System.out.println(stateView.getValue());
        state.setValue("b");
        System.out.println(state.getValue() + ":" + state.component1());
        state.component2("c");
        System.out.println(state.getValue());
        Composer composer = null;
        final int[] calcCount = {0};
        String remembered = ComposerKt.remember(composer, new Supplier<String>() {
            @Override
            public String get() {
                calcCount[0]++;
                return "remembered";
            }
        });
        System.out.println(remembered + ":" + calcCount[0]);
        System.out.println(RuntimeKt.mutableStateOf("r").getValue());
        MutableState<Integer> counter = SnapshotStateKt.mutableIntStateOf(1);
        System.out.println(counter.getValue() + 1);

        ComponentActivity componentActivity = new ComponentActivity();
        System.out.println(componentActivity.getLifecycle().getCurrentState());
        componentActivity.onCreate(null);
        componentActivity.onStart();
        componentActivity.onResume();
        System.out.println(componentActivity.getLifecycle().getCurrentState());
        componentActivity.onPause();
        System.out.println(componentActivity.getLifecycle().getCurrentState());
        componentActivity.onStop();
        System.out.println(componentActivity.getLifecycle().getCurrentState());
        componentActivity.onDestroy();
        System.out.println(componentActivity.getLifecycle().getCurrentState());

        act.onDestroy();
        System.out.println("cleared:" + vm.cleared + ":" + (act.getLifecycle().getCurrentState() == Lifecycle.State.DESTROYED));
        System.out.println("done");
    }
}
