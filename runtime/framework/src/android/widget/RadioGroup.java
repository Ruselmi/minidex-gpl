package android.widget;

import android.content.Context;
import android.view.View;

public class RadioGroup extends LinearLayout {
    public interface OnCheckedChangeListener {
        void onCheckedChanged(RadioGroup group, int checkedId);
    }

    private int checkedId = -1;
    private boolean protectFromCheckedChange;
    private OnCheckedChangeListener listener;

    public RadioGroup(Context context) {
        super(context);
        setOrientation(VERTICAL);
    }

    public RadioGroup(Context context, android.util.AttributeSet attrs) {
        super(context);
        setOrientation(VERTICAL);
    }

    public void setOnCheckedChangeListener(OnCheckedChangeListener listener) {
        this.listener = listener;
    }

    public int getCheckedRadioButtonId() {
        return checkedId;
    }

    public void check(int id) {
        if (id != -1 && id == checkedId) {
            return;
        }
        if (checkedId != -1) {
            setCheckedStateForView(checkedId, false);
        }
        int previous = checkedId;
        checkedId = id;
        if (id != -1) {
            View view = findViewById(id);
            if (!(view instanceof RadioButton)) {
                checkedId = previous;
                if (previous != -1) {
                    setCheckedStateForView(previous, true);
                }
                return;
            }
            setCheckedStateForView(id, true);
        }
        notifyChanged();
    }

    public void clearCheck() {
        check(-1);
    }

    @Override
    public void addView(View child, int index, android.view.ViewGroup.LayoutParams params) {
        super.addView(child, index, params);
        if (child instanceof RadioButton) {
            RadioButton button = (RadioButton) child;
            if (button.isChecked()) {
                protectFromCheckedChange = true;
                if (checkedId != -1) {
                    setCheckedStateForView(checkedId, false);
                }
                protectFromCheckedChange = false;
                setCheckedId(button.getId());
            }
        }
    }

    void onRadioButtonChecked(RadioButton button) {
        if (protectFromCheckedChange) {
            return;
        }
        int id = button.getId();
        if (id == checkedId) {
            return;
        }
        int previous = checkedId;
        checkedId = id;
        if (previous != -1) {
            setCheckedStateForView(previous, false);
        }
        notifyChanged();
    }

    private void setCheckedStateForView(int viewId, boolean checked) {
        View view = findViewById(viewId);
        if (!(view instanceof RadioButton)) {
            return;
        }
        boolean wasProtect = protectFromCheckedChange;
        protectFromCheckedChange = true;
        ((RadioButton) view).setChecked(checked);
        protectFromCheckedChange = wasProtect;
    }

    private void setCheckedId(int id) {
        if (checkedId != id) {
            checkedId = id;
            notifyChanged();
        }
    }

    private void notifyChanged() {
        if (listener != null) {
            listener.onCheckedChanged(this, checkedId);
        }
    }
}
