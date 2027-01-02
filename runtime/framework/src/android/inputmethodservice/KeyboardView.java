package android.inputmethodservice;

import android.content.Context;
import android.graphics.Canvas;
import android.view.View;

public class KeyboardView extends View {
    public interface OnKeyboardActionListener {
        void onPress(int primaryCode);

        void onRelease(int primaryCode);

        void onKey(int primaryCode, int[] keyCodes);

        void onText(CharSequence text);

        void swipeLeft();

        void swipeRight();

        void swipeDown();

        void swipeUp();
    }

    private Keyboard keyboard;
    private OnKeyboardActionListener listener;
    private boolean previewEnabled = true;
    private boolean shifted;
    private boolean shiftedKey;

    public KeyboardView(Context context) {
        super(context);
    }

    public KeyboardView(Context context, android.util.AttributeSet attrs) {
        super(context, attrs);
    }

    public KeyboardView(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        super(context, attrs, defStyleAttr);
    }

    public void setKeyboard(Keyboard keyboard) {
        this.keyboard = keyboard;
        this.shifted = keyboard != null && keyboard.isShifted();
    }

    public Keyboard getKeyboard() {
        return keyboard;
    }

    public void setOnKeyboardActionListener(OnKeyboardActionListener listener) {
        this.listener = listener;
    }

    public OnKeyboardActionListener getOnKeyboardActionListener() {
        return listener;
    }

    public void setPreviewEnabled(boolean previewEnabled) {
        this.previewEnabled = previewEnabled;
    }

    public boolean isPreviewEnabled() {
        return previewEnabled;
    }

    public void setShifted(boolean shifted) {
        this.shifted = shifted;
    }

    public boolean isShifted() {
        return shifted;
    }

    public void setShiftedKey(boolean shiftedKey) {
        this.shiftedKey = shiftedKey;
    }

    public boolean isShiftedKey() {
        return shiftedKey;
    }

    public void setProximityCorrectionEnabled(boolean enabled) {}

    public boolean isProximityCorrectionEnabled() {
        return false;
    }

    public void invalidateAllKeys() {}

    public void invalidateKey(int keyIndex) {}

    public void closing() {}

    public void onPress(int primaryCode) {
        if (listener != null) {
            listener.onPress(primaryCode);
        }
    }

    public void onRelease(int primaryCode) {
        if (listener != null) {
            listener.onRelease(primaryCode);
        }
    }

    public void onKey(int primaryCode, int[] keyCodes) {
        if (listener != null) {
            listener.onKey(primaryCode, keyCodes);
        }
    }

    public void onText(CharSequence text) {
        if (listener != null) {
            listener.onText(text);
        }
    }

    public void swipeLeft() {
        if (listener != null) {
            listener.swipeLeft();
        }
    }

    public void swipeRight() {
        if (listener != null) {
            listener.swipeRight();
        }
    }

    public void swipeDown() {
        if (listener != null) {
            listener.swipeDown();
        }
    }

    public void swipeUp() {
        if (listener != null) {
            listener.swipeUp();
        }
    }

    public void onDraw(Canvas canvas) {}

    public void onMeasure(int widthMeasureSpec, int heightMeasureSpec) {
        setMeasuredDimension(getDefaultSize(getSuggestedMinimumWidth(), widthMeasureSpec),
                getDefaultSize(getSuggestedMinimumHeight(), heightMeasureSpec));
    }
}
