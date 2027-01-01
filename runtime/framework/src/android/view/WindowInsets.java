package android.view;

public class WindowInsets {
    private final int left;
    private final int top;
    private final int right;
    private final int bottom;

    public WindowInsets(int left, int top, int right, int bottom) {
        this.left = left;
        this.top = top;
        this.right = right;
        this.bottom = bottom;
    }

    public int getSystemWindowInsetLeft() {
        return left;
    }

    public int getSystemWindowInsetTop() {
        return top;
    }

    public int getSystemWindowInsetRight() {
        return right;
    }

    public int getSystemWindowInsetBottom() {
        return bottom;
    }

    public WindowInsets replaceSystemWindowInsets(int left, int top, int right, int bottom) {
        return new WindowInsets(left, top, right, bottom);
    }

    public WindowInsets consumeSystemWindowInsets() {
        return this;
    }

    public WindowInsets(android.view.WindowInsets other) { this(0, 0, 0, 0); }
    public android.view.WindowInsets consumeDisplayCutout() { return null; }
    public android.view.WindowInsets consumeStableInsets() { return null; }
    public boolean equals(java.lang.Object p0) { return false; }
    public android.view.DisplayCutout getDisplayCutout() { return null; }
    public android.graphics.Insets getInsets(int p0) { return null; }
    public android.graphics.Insets getMandatorySystemGestureInsets() { return null; }
    public int getStableInsetBottom() { return 0; }
    public int getStableInsetLeft() { return 0; }
    public int getStableInsetRight() { return 0; }
    public int getStableInsetTop() { return 0; }
    public android.graphics.Insets getSystemGestureInsets() { return null; }
    public android.graphics.Insets getTappableElementInsets() { return null; }
    public int hashCode() { return 0; }
    public android.view.WindowInsets inset(int p0, int p1, int p2, int p3) { return null; }
    public boolean isConsumed() { return false; }
    public boolean isRound() { return false; }
    public static class Builder {
        public Builder() {}
        public Builder(android.view.WindowInsets p0) {}
        public android.view.WindowInsets build() { return null; }
        public android.view.WindowInsets.Builder setInsets(int p0, android.graphics.Insets p1) { return null; }
        public android.view.WindowInsets.Builder setMandatorySystemGestureInsets(android.graphics.Insets p0) { return null; }
        public android.view.WindowInsets.Builder setStableInsets(android.graphics.Insets p0) { return null; }
        public android.view.WindowInsets.Builder setSystemGestureInsets(android.graphics.Insets p0) { return null; }
        public android.view.WindowInsets.Builder setSystemWindowInsets(android.graphics.Insets p0) { return null; }
        public android.view.WindowInsets.Builder setTappableElementInsets(android.graphics.Insets p0) { return null; }
    }
    public static class Type {
        public static int captionBar() { return 0; }
        public static int displayCutout() { return 0; }
        public static int ime() { return 0; }
        public static int mandatorySystemGestures() { return 0; }
        public static int navigationBars() { return 0; }
        public static int statusBars() { return 0; }
        public static int systemGestures() { return 0; }
        public static int tappableElement() { return 0; }
    }
}
