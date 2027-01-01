package android.view.accessibility;

import android.graphics.Rect;
import android.os.Bundle;

public class AccessibilityNodeInfo {
    public static class CollectionInfo {
        public static CollectionInfo obtain(int rowCount, int columnCount, boolean hierarchical) {
            return new CollectionInfo();
        }

        public static CollectionInfo obtain(int rowCount, int columnCount, boolean hierarchical,
                int selectionMode) {
            return new CollectionInfo();
        }

        private CollectionInfo() {}
    }

    public static class CollectionItemInfo {
        public static CollectionItemInfo obtain(int rowIndex, int rowSpan, int columnIndex,
                int columnSpan, boolean heading) {
            return new CollectionItemInfo();
        }

        private CollectionItemInfo() {}
    
    public static android.view.accessibility.AccessibilityNodeInfo.CollectionItemInfo obtain(int p0, int p1, int p2, int p3, boolean p4, boolean p5) { return null; }
}

    public static class AccessibilityAction {
        public static final AccessibilityAction ACTION_CLICK =
                new AccessibilityAction(16, "click");

        private final int id;
        private final CharSequence label;

        public AccessibilityAction(int actionId, CharSequence label) {
            this.id = actionId;
            this.label = label;
        }

        public int getId() {
            return id;
        }

        public CharSequence getLabel() {
            return label;
        }
    }

    public static final int ACTION_CLICK = 16;
    public static final int ACTION_LONG_CLICK = 32;
    public static final int ACTION_FOCUS = 1;
    public static final int ACTION_CLEAR_FOCUS = 2;
    public static final int ACTION_SELECT = 4;
    public static final int ACTION_CLEAR_SELECTION = 8;
    public static final int ACTION_SCROLL_FORWARD = 4096;
    public static final int ACTION_SCROLL_BACKWARD = 8192;
    public static final int ACTION_ACCESSIBILITY_FOCUS = 64;
    public static final int ACTION_CLEAR_ACCESSIBILITY_FOCUS = 128;

    private CharSequence text;
    private CharSequence contentDescription;
    private CharSequence className;
    private CharSequence paneTitle;
    private CharSequence hintText;
    private CharSequence stateDescription;
    private boolean clickable;
    private boolean checkable;
    private boolean checked;
    private boolean enabled;
    private boolean focusable;
    private boolean password;
    private boolean scrollable;
    private boolean dismissable;
    private boolean accessibilityFocused;
    private boolean screenReaderFocusable;
    private boolean heading;
    private boolean showingHintText;
    private Rect boundsInParent = new Rect();
    private Rect boundsInScreen = new Rect();
    private String uniqueId;

    private AccessibilityNodeInfo() {}

    public static AccessibilityNodeInfo obtain() {
        return new AccessibilityNodeInfo();
    }

    public static AccessibilityNodeInfo obtain(android.view.View source) {
        return new AccessibilityNodeInfo();
    }

    public CharSequence getText() {
        return text;
    }

    public void setText(CharSequence text) {
        this.text = text;
    }

    public CharSequence getContentDescription() {
        return contentDescription;
    }

    public void setContentDescription(CharSequence contentDescription) {
        this.contentDescription = contentDescription;
    }

    public CharSequence getClassName() {
        return className;
    }

    public void setClassName(CharSequence className) {
        this.className = className;
    }

    public void setClickable(boolean clickable) {
        this.clickable = clickable;
    }

    public void setCheckable(boolean checkable) {
        this.checkable = checkable;
    }

    public void setChecked(boolean checked) {
        this.checked = checked;
    }

    public boolean isChecked() {
        return checked;
    }

    public void setEnabled(boolean enabled) {
        this.enabled = enabled;
    }

    public boolean isEnabled() {
        return enabled;
    }

    public boolean isFocusable() {
        return focusable;
    }

    public void setFocusable(boolean focusable) {
        this.focusable = focusable;
    }

    public boolean isPassword() {
        return password;
    }

    public void setPassword(boolean password) {
        this.password = password;
    }

    public boolean isScrollable() {
        return scrollable;
    }

    public void setScrollable(boolean scrollable) {
        this.scrollable = scrollable;
    }

    public void setDismissable(boolean dismissable) {
        this.dismissable = dismissable;
    }

    public void setAccessibilityFocused(boolean focused) {
        this.accessibilityFocused = focused;
    }

    public void setScreenReaderFocusable(boolean screenReaderFocusable) {
        this.screenReaderFocusable = screenReaderFocusable;
    }

    public void setHeading(boolean heading) {
        this.heading = heading;
    }

    public void setShowingHintText(boolean showingHintText) {
        this.showingHintText = showingHintText;
    }

    public boolean isShowingHintText() {
        return showingHintText;
    }

    public void setPaneTitle(CharSequence paneTitle) {
        this.paneTitle = paneTitle;
    }

    public void setHintText(CharSequence hintText) {
        this.hintText = hintText;
    }

    public void setStateDescription(CharSequence stateDescription) {
        this.stateDescription = stateDescription;
    }

    public void setBoundsInParent(Rect bounds) {
        if (bounds != null) {
            boundsInParent.set(bounds);
        }
    }

    public void setBoundsInScreen(Rect bounds) {
        if (bounds != null) {
            boundsInScreen.set(bounds);
        }
    }

    public void getBoundsInScreen(Rect outBounds) {
        if (outBounds != null) {
            outBounds.set(boundsInScreen);
        }
    }

    public void setCollectionInfo(CollectionInfo info) {}

    public void setCollectionItemInfo(CollectionItemInfo info) {}

    public void addAction(int action) {}

    public void addAction(AccessibilityAction action) {}

    public boolean removeAction(AccessibilityAction action) {
        return false;
    }

    public void setTraversalAfter(android.view.View view) {}

    public void setLabelFor(android.view.View view) {}

    public void setLabeledBy(android.view.View view) {}

    public boolean performAction(int action, Bundle arguments) {
        return false;
    }

    public Bundle getExtras() {
        return new Bundle();
    }

    public String getUniqueId() {
        return uniqueId;
    }

    public void setUniqueId(String uniqueId) {
        this.uniqueId = uniqueId;
    }

    public void addChild(android.view.View p0, int p1) {}
    public boolean equals(java.lang.Object p0) { return false; }
    public java.util.List getActionList() { return null; }
    public int getActions() { return 0; }
    public void getBoundsInParent(android.graphics.Rect p0) {}
    public int getChildCount() { return 0; }
    public java.lang.CharSequence getPackageName() { return null; }
    public java.lang.String getViewIdResourceName() { return null; }
    public int hashCode() { return 0; }
    public boolean isCheckable() { return false; }
    public boolean isClickable() { return false; }
    public boolean isFocused() { return false; }
    public boolean isLongClickable() { return false; }
    public boolean isSelected() { return false; }
    public static android.view.accessibility.AccessibilityNodeInfo obtain(android.view.accessibility.AccessibilityNodeInfo p0) { return null; }
    public void setError(java.lang.CharSequence p0) {}
    public void setFocused(boolean p0) {}
    public void setMaxTextLength(int p0) {}
    public void setPackageName(java.lang.CharSequence p0) {}
    public void setParent(android.view.View p0) {}
    public void setParent(android.view.View p0, int p1) {}
    public void setSource(android.view.View p0, int p1) {}
    public void setVisibleToUser(boolean p0) {}
}
