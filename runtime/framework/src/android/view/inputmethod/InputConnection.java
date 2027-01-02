package android.view.inputmethod;

public interface InputConnection {
    int GET_TEXT_WITH_STYLES = 0x0001;
    int GET_EXTRACTED_TEXT_MONITOR = 0x0001;

    boolean commitText(CharSequence text, int newCursorPosition);

    boolean deleteSurroundingText(int beforeLength, int afterLength);

    CharSequence getTextBeforeCursor(int n, int flags);

    CharSequence getTextAfterCursor(int n, int flags);

    boolean finishComposingText();

    boolean setSelection(int start, int end);

    default boolean beginBatchEdit() { return false; }
    default boolean endBatchEdit() { return false; }
    default boolean setComposingText(CharSequence text, int newCursorPosition) { return false; }
    default boolean setComposingRegion(int start, int end) { return false; }
    default boolean deleteSurroundingTextInCodePoints(int beforeLength, int afterLength) { return false; }
    default CharSequence getSelectedText(int flags) { return null; }
    default boolean sendKeyEvent(android.view.KeyEvent event) { return false; }
    default boolean clearMetaKeyStates(int states) { return false; }
    default boolean performEditorAction(int editorAction) { return false; }
    default boolean performContextMenuAction(int id) { return false; }
    default boolean commitCompletion(android.view.inputmethod.CompletionInfo text) { return false; }
    default boolean requestCursorUpdates(int cursorUpdateMode) { return false; }
    default android.os.Handler getHandler() { return null; }
    default void closeConnection() {}
}
