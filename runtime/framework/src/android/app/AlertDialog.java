package android.app;

import android.content.Context;
import android.content.DialogInterface;

public class AlertDialog extends Dialog {
    private String message;
    private String positiveText;
    private String negativeText;
    private DialogInterface.OnClickListener positiveListener;
    private DialogInterface.OnClickListener negativeListener;

    protected AlertDialog(Context context) {
        super(context);
    }

    protected AlertDialog(Context context, int themeResId) {
        super(context, themeResId);
    }

    public String getMessage() {
        return message;
    }

    public String getPositiveButtonText() {
        return positiveText;
    }

    public String getNegativeButtonText() {
        return negativeText;
    }

    public boolean performPositiveClick() {
        if (positiveListener == null) {
            return false;
        }
        positiveListener.onClick(this, DialogInterface.BUTTON_POSITIVE);
        return true;
    }

    public boolean performNegativeClick() {
        if (negativeListener == null) {
            return false;
        }
        negativeListener.onClick(this, DialogInterface.BUTTON_NEGATIVE);
        return true;
    }

    public static class Builder {
        private final Context context;
        private String title;
        private String message;
        private String positiveText;
        private String negativeText;
        private DialogInterface.OnClickListener positiveListener;
        private DialogInterface.OnClickListener negativeListener;
        private boolean cancelable = true;

        public Builder(Context context) {
            this.context = context;
        }

        public Builder(Context context, int themeResId) {
            this.context = context;
        }

        public Builder setTitle(CharSequence title) {
            this.title = title != null ? title.toString() : null;
            return this;
        }

        public Builder setTitle(int titleId) {
            this.title = "";
            return this;
        }

        public Builder setMessage(CharSequence message) {
            this.message = message != null ? message.toString() : null;
            return this;
        }

        public Builder setMessage(int messageId) {
            this.message = "";
            return this;
        }

        public Builder setPositiveButton(CharSequence text, DialogInterface.OnClickListener listener) {
            this.positiveText = text != null ? text.toString() : null;
            this.positiveListener = listener;
            return this;
        }

        public Builder setPositiveButton(int textId, DialogInterface.OnClickListener listener) {
            this.positiveText = "";
            this.positiveListener = listener;
            return this;
        }

        public Builder setNegativeButton(CharSequence text, DialogInterface.OnClickListener listener) {
            this.negativeText = text != null ? text.toString() : null;
            this.negativeListener = listener;
            return this;
        }

        public Builder setNegativeButton(int textId, DialogInterface.OnClickListener listener) {
            this.negativeText = "";
            this.negativeListener = listener;
            return this;
        }

        public Builder setCancelable(boolean cancelable) {
            this.cancelable = cancelable;
            return this;
        }

        public AlertDialog create() {
            AlertDialog dialog = new AlertDialog(context);
            dialog.setTitle(title);
            dialog.message = message;
            dialog.positiveText = positiveText;
            dialog.negativeText = negativeText;
            dialog.positiveListener = positiveListener;
            dialog.negativeListener = negativeListener;
            dialog.setCancelable(cancelable);
            return dialog;
        }

        public AlertDialog show() {
            AlertDialog dialog = create();
            dialog.show();
            return dialog;
        }
    
    public android.app.AlertDialog.Builder setItems(java.lang.CharSequence[] p0, android.content.DialogInterface.OnClickListener p1) { return null; }
    public android.app.AlertDialog.Builder setNeutralButton(java.lang.CharSequence p0, android.content.DialogInterface.OnClickListener p1) { return null; }
    public android.app.AlertDialog.Builder setOnCancelListener(android.content.DialogInterface.OnCancelListener p0) { return null; }
    public android.app.AlertDialog.Builder setSingleChoiceItems(java.lang.CharSequence[] p0, int p1, android.content.DialogInterface.OnClickListener p2) { return null; }
    public android.app.AlertDialog.Builder setView(android.view.View p0) { return null; }
}
}
