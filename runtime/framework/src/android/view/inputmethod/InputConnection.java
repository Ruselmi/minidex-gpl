package android.view.inputmethod;

public interface InputConnection {
    boolean commitText(CharSequence text, int newCursorPosition);

    boolean deleteSurroundingText(int beforeLength, int afterLength);

    CharSequence getTextBeforeCursor(int n, int flags);

    CharSequence getTextAfterCursor(int n, int flags);

    boolean finishComposingText();

    boolean setSelection(int start, int end);

    default boolean beginBatchEdit() { return false; }
    default boolean endBatchEdit() { return false; }
}
