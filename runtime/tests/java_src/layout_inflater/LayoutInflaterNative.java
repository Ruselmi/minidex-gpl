import android.app.Activity;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.TextView;

public class LayoutInflaterNative {
    static final int LAYOUT = 0x7f020000;
    static final int ID_LABEL = 0x7f030001;
    static final int ID_BUTTON = 0x7f030002;

    public static void main(String[] args) {
        try {
            run();
        } catch (RuntimeException e) {
            e.printStackTrace();
            System.out.println("caught=" + e);
        }
    }

    static void run() {
        Activity a = new Activity();
        LayoutInflater li = LayoutInflater.from(a);
        FrameLayout parent = new FrameLayout(a);

        View detached = li.inflate(LAYOUT, parent, false);
        System.out.println(detached != null);
        System.out.println(detached == parent);
        System.out.println(parent.getChildCount());
        System.out.println(detached instanceof LinearLayout);
        View button = detached.findViewById(ID_BUTTON);
        System.out.println(button != null);
        System.out.println(button instanceof Button);
        System.out.println(((Button) button).getText());
        TextView label = (TextView) detached.findViewById(ID_LABEL);
        System.out.println(label != null);
        System.out.println(label.getText());

        View attached = li.inflate(LAYOUT, parent, true);
        System.out.println(attached == parent);
        System.out.println(parent.getChildCount());
        System.out.println(parent.findViewById(ID_BUTTON) != null);

        View twoArg = li.inflate(LAYOUT, parent);
        System.out.println(twoArg == parent);
        System.out.println(parent.getChildCount());

        View bare = li.inflate(LAYOUT, null);
        System.out.println(bare != null);
        System.out.println(bare.findViewById(ID_BUTTON) != null);
        System.out.println(bare instanceof ViewGroup);

        View fallback = li.inflate(1, null);
        System.out.println(fallback instanceof FrameLayout);
    }
}
