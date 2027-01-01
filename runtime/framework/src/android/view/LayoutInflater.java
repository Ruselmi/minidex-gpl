package android.view;

import android.content.Context;
import android.util.AttributeSet;
import android.widget.Button;
import android.widget.CheckBox;
import android.widget.EditText;
import android.widget.FrameLayout;
import android.widget.ImageButton;
import android.widget.ImageView;
import android.widget.LinearLayout;
import android.widget.ProgressBar;
import android.widget.RelativeLayout;
import android.widget.ScrollView;
import android.widget.TextView;
import android.widget.Toolbar;

public class LayoutInflater {
    public interface Factory {
        View onCreateView(String name, Context context, AttributeSet attrs);
    }

    public interface Factory2 extends Factory {
        View onCreateView(View parent, String name, Context context, AttributeSet attrs);
    }

    private final Context context;
    private Factory factory;
    private Factory2 factory2;

    public LayoutInflater(Context context) {
        this.context = context;
    }

    public static LayoutInflater from(Context context) {
        return new LayoutInflater(context);
    }

    public Context getContext() {
        return context;
    }

    public LayoutInflater cloneInContext(Context newContext) {
        LayoutInflater copy = new LayoutInflater(newContext);
        copy.factory = factory;
        copy.factory2 = factory2;
        return copy;
    }

    public Factory getFactory() {
        return factory;
    }

    public void setFactory(Factory factory) {
        this.factory = factory;
        if (factory instanceof Factory2) {
            this.factory2 = (Factory2) factory;
        }
    }

    public Factory2 getFactory2() {
        return factory2;
    }

    public void setFactory2(Factory2 factory) {
        this.factory2 = factory;
        this.factory = factory;
    }

    public View createView(String name, AttributeSet attrs) {
        return createView(null, name, attrs);
    }

    public View createView(View parent, String name, AttributeSet attrs) {
        if (factory2 != null) {
            View v = factory2.onCreateView(parent, name, context, attrs);
            if (v != null) {
                return v;
            }
        } else if (factory != null) {
            View v = factory.onCreateView(name, context, attrs);
            if (v != null) {
                return v;
            }
        }
        if (name == null) {
            return null;
        }
        String tag = name;
        if (tag.startsWith("android.widget.")) {
            tag = tag.substring("android.widget.".length());
        } else if (tag.startsWith("android.view.")) {
            tag = tag.substring("android.view.".length());
        } else if (tag.startsWith("android.webkit.")) {
            tag = tag.substring("android.webkit.".length());
        }
        if (tag.equals("View")) {
            return new View(context);
        }
        if (tag.equals("ViewGroup")) {
            return new ViewGroup(context);
        }
        if (tag.equals("ViewStub")) {
            return new ViewStub(context);
        }
        if (tag.equals("TextView")) {
            return new TextView(context);
        }
        if (tag.equals("Button")) {
            return new Button(context);
        }
        if (tag.equals("ImageButton")) {
            return new ImageButton(context);
        }
        if (tag.equals("ImageView")) {
            return new ImageView(context);
        }
        if (tag.equals("EditText")) {
            return new EditText(context);
        }
        if (tag.equals("CheckBox")) {
            return new CheckBox(context);
        }
        if (tag.equals("ProgressBar")) {
            return new ProgressBar(context);
        }
        if (tag.equals("LinearLayout")) {
            return new LinearLayout(context);
        }
        if (tag.equals("FrameLayout")) {
            return new FrameLayout(context);
        }
        if (tag.equals("RelativeLayout")) {
            return new RelativeLayout(context);
        }
        if (tag.equals("ScrollView")) {
            return new ScrollView(context);
        }
        if (tag.equals("Toolbar")) {
            return new Toolbar(context);
        }
        return null;
    }

    public View inflate(int resource, ViewGroup root) {
        return inflate(resource, root, root != null);
    }

    public View inflate(int resource, ViewGroup root, boolean attachToRoot) {
        View view = new FrameLayout(context);
        if (root != null) {
            if (attachToRoot) {
                root.addView(view);
                return root;
            }
        }
        return view;
    }
}
