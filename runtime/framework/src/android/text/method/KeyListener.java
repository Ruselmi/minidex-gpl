package android.text.method;

public interface KeyListener {
    int getInputType();

    boolean onKeyDown(android.view.View view, android.text.Spannable text, int keyCode, android.view.KeyEvent event);

    boolean onKeyUp(android.view.View view, android.text.Spannable text, int keyCode, android.view.KeyEvent event);

    boolean onKeyOther(android.view.View view, android.text.Spannable text, android.view.KeyEvent event);

    void clearMetaKeyState(android.view.View view, android.text.Editable content, int states);

    default boolean onKeyDown(android.view.View p0, android.text.Editable p1, int p2, android.view.KeyEvent p3) { return false; }
    default boolean onKeyOther(android.view.View p0, android.text.Editable p1, android.view.KeyEvent p2) { return false; }
    default boolean onKeyUp(android.view.View p0, android.text.Editable p1, int p2, android.view.KeyEvent p3) { return false; }
}
