package android.content;

public interface DialogInterface {
    int BUTTON_POSITIVE = -1;
    int BUTTON_NEGATIVE = -2;
    int BUTTON_NEUTRAL = -3;

    void cancel();

    void dismiss();

    interface OnClickListener {
        void onClick(DialogInterface dialog, int which);
    }

    interface OnCancelListener {
        void onCancel(DialogInterface dialog);
    }

    interface OnDismissListener {
        void onDismiss(DialogInterface dialog);
    }

    public static class OnKeyListener {
        public boolean onKey(android.content.DialogInterface p0, int p1, android.view.KeyEvent p2) { return false; }
    }
    public static class OnMultiChoiceClickListener {
        public void onClick(android.content.DialogInterface p0, int p1, boolean p2) {}
    }
}
