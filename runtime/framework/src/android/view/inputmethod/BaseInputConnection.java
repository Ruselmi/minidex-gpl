package android.view.inputmethod;

import android.os.Handler;
import android.text.Editable;
import android.view.KeyEvent;
import android.view.View;
import android.widget.TextView;

public class BaseInputConnection implements InputConnection {
    protected View targetView;
    protected Editable editable;
    private boolean fullEditor;
    private boolean batchEdit;

    public BaseInputConnection(View targetView, boolean fullEditor) {
        this.targetView = targetView;
        this.fullEditor = fullEditor;
    }

    public BaseInputConnection(Editable target, boolean fullEditor) {
        this.editable = target;
        this.fullEditor = fullEditor;
    }

    public Editable getEditable() {
        if (editable != null) {
            return editable;
        }
        if (targetView instanceof TextView) {
            TextView tv = (TextView) targetView;
            Editable ed = tv.getEditableText();
            if (ed != null) {
                return ed;
            }
        }
        return null;
    }

    public boolean isComposing() {
        return false;
    }

    private String currentText() {
        if (editable != null) {
            return editable.toString();
        }
        if (targetView instanceof TextView) {
            return ((TextView) targetView).getText();
        }
        return "";
    }

    private int selectionStart() {
        if (editable != null) {
            return 0;
        }
        if (targetView instanceof TextView) {
            int s = ((TextView) targetView).getSelectionStart();
            if (s < 0) {
                return 0;
            }
            if (s > currentText().length()) {
                return currentText().length();
            }
            return s;
        }
        return 0;
    }

    private int selectionEnd() {
        if (editable != null) {
            return 0;
        }
        if (targetView instanceof TextView) {
            int e = ((TextView) targetView).getSelectionEnd();
            if (e < 0) {
                return currentText().length();
            }
            if (e > currentText().length()) {
                return currentText().length();
            }
            return e;
        }
        return 0;
    }

    private void replaceRange(int start, int end, String replacement) {
        if (editable != null) {
            editable.replace(start, end, replacement);
            return;
        }
        if (targetView instanceof TextView) {
            ((TextView) targetView).replaceTextRange(start, end, replacement);
        }
    }

    private void moveSelection(int start, int end) {
        if (editable != null) {
            return;
        }
        if (targetView instanceof TextView) {
            ((TextView) targetView).setSelection(start, end);
        }
    }

    private static int clamp(int value, int min, int max) {
        if (value < min) {
            return min;
        }
        if (value > max) {
            return max;
        }
        return value;
    }

    @Override
    public boolean commitText(CharSequence text, int newCursorPosition) {
        String insert = text == null ? "" : text.toString();
        String current = currentText();
        int selStart = clamp(selectionStart(), 0, current.length());
        int selEnd = clamp(selectionEnd(), 0, current.length());
        if (selStart > selEnd) {
            int t = selStart;
            selStart = selEnd;
            selEnd = t;
        }
        replaceRange(selStart, selEnd, insert);
        int cursor;
        if (newCursorPosition > 0) {
            cursor = selStart + insert.length() + (newCursorPosition - 1);
        } else {
            cursor = selStart + newCursorPosition;
        }
        cursor = clamp(cursor, 0, current.length() - (selEnd - selStart) + insert.length());
        moveSelection(cursor, cursor);
        return true;
    }

    @Override
    public boolean setComposingText(CharSequence text, int newCursorPosition) {
        return commitText(text, newCursorPosition);
    }

    @Override
    public boolean setComposingRegion(int start, int end) {
        int len = currentText().length();
        int s = clamp(start, 0, len);
        int e = clamp(end, 0, len);
        if (s > e) {
            int t = s;
            s = e;
            e = t;
        }
        moveSelection(s, e);
        return true;
    }

    @Override
    public boolean finishComposingText() {
        return true;
    }

    @Override
    public boolean deleteSurroundingText(int beforeLength, int afterLength) {
        String current = currentText();
        int selStart = clamp(selectionStart(), 0, current.length());
        int selEnd = clamp(selectionEnd(), 0, current.length());
        if (selStart > selEnd) {
            int t = selStart;
            selStart = selEnd;
            selEnd = t;
        }
        int delStart = selStart - Math.max(0, beforeLength);
        if (delStart < 0) {
            delStart = 0;
        }
        int delEnd = selEnd + Math.max(0, afterLength);
        if (delEnd > current.length()) {
            delEnd = current.length();
        }
        if (delEnd < delStart) {
            delEnd = delStart;
        }
        replaceRange(delStart, delEnd, "");
        int cursor = clamp(delStart, 0, current.length() - (delEnd - delStart));
        moveSelection(cursor, cursor);
        return true;
    }

    @Override
    public boolean deleteSurroundingTextInCodePoints(int beforeLength, int afterLength) {
        return deleteSurroundingText(beforeLength, afterLength);
    }

    @Override
    public CharSequence getTextBeforeCursor(int n, int flags) {
        String current = currentText();
        int selStart = clamp(selectionStart(), 0, current.length());
        int from = selStart - Math.max(0, n);
        if (from < 0) {
            from = 0;
        }
        return current.substring(from, selStart);
    }

    @Override
    public CharSequence getTextAfterCursor(int n, int flags) {
        String current = currentText();
        int selEnd = clamp(selectionEnd(), 0, current.length());
        int to = selEnd + Math.max(0, n);
        if (to > current.length()) {
            to = current.length();
        }
        return current.substring(selEnd, to);
    }

    @Override
    public CharSequence getSelectedText(int flags) {
        String current = currentText();
        int selStart = clamp(selectionStart(), 0, current.length());
        int selEnd = clamp(selectionEnd(), 0, current.length());
        if (selStart > selEnd) {
            int t = selStart;
            selStart = selEnd;
            selEnd = t;
        }
        return current.substring(selStart, selEnd);
    }

    @Override
    public boolean setSelection(int start, int end) {
        int len = currentText().length();
        moveSelection(clamp(start, 0, len), clamp(end, 0, len));
        return true;
    }

    @Override
    public boolean beginBatchEdit() {
        batchEdit = true;
        return true;
    }

    @Override
    public boolean endBatchEdit() {
        batchEdit = false;
        return true;
    }

    @Override
    public boolean sendKeyEvent(KeyEvent event) {
        if (event == null) {
            return false;
        }
        int action = event.getAction();
        if (action == KeyEvent.ACTION_UP) {
            return true;
        }
        int code = event.getKeyCode();
        String current = currentText();
        int selStart = clamp(selectionStart(), 0, current.length());
        int selEnd = clamp(selectionEnd(), 0, current.length());
        if (selStart > selEnd) {
            int t = selStart;
            selStart = selEnd;
            selEnd = t;
        }
        if (code == KeyEvent.KEYCODE_DEL) {
            if (selEnd > selStart) {
                replaceRange(selStart, selEnd, "");
                moveSelection(selStart, selStart);
                return true;
            }
            if (selStart > 0) {
                replaceRange(selStart - 1, selStart, "");
                moveSelection(selStart - 1, selStart - 1);
                return true;
            }
            return true;
        }
        if (code == KeyEvent.KEYCODE_ENTER) {
            replaceRange(selStart, selEnd, "\n");
            moveSelection(selStart + 1, selStart + 1);
            return true;
        }
        if (code >= 7 && code <= 16) {
            replaceRange(selStart, selEnd, String.valueOf((char) ('0' + (code - 7))));
            moveSelection(selStart + 1, selStart + 1);
            return true;
        }
        if (code >= 29 && code <= 54) {
            replaceRange(selStart, selEnd, String.valueOf((char) ('a' + (code - 29))));
            moveSelection(selStart + 1, selStart + 1);
            return true;
        }
        return true;
    }

    @Override
    public boolean performEditorAction(int editorAction) {
        if (targetView instanceof TextView) {
            ((TextView) targetView).performEditorAction(editorAction);
            return true;
        }
        return false;
    }

    @Override
    public boolean clearMetaKeyStates(int states) {
        return true;
    }

    @Override
    public boolean performContextMenuAction(int id) {
        return true;
    }

    @Override
    public boolean commitCompletion(CompletionInfo text) {
        return true;
    }

    @Override
    public boolean requestCursorUpdates(int cursorUpdateMode) {
        return false;
    }

    @Override
    public Handler getHandler() {
        return null;
    }

    @Override
    public void closeConnection() {
        batchEdit = false;
    }
}
