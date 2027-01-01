package android.view;

public interface WindowManager {
    Display getDefaultDisplay();

    WindowMetrics getCurrentWindowMetrics();

    WindowMetrics getMaximumWindowMetrics();

    class LayoutParams extends ViewGroup.LayoutParams {
        public static final int FLAG_FULLSCREEN = 0x00000400;
        public static final int FLAG_KEEP_SCREEN_ON = 0x00000080;
        public static final int FLAG_LAYOUT_IN_SCREEN = 0x00000100;
        public static final int FLAG_LAYOUT_NO_LIMITS = 0x00000200;
        public static final int FLAG_NO_FOCUS = 0x00000008;
        public static final int FLAG_NOT_FOCUSABLE = 0x00000008;
        public static final int FLAG_NOT_TOUCHABLE = 0x00000010;
        public static final int FLAG_NOT_TOUCH_MODAL = 0x00000020;
        public static final int FLAG_SECURE = 0x00002000;
        public static final int FLAG_DIM_BEHIND = 0x00000002;
        public static final int FLAG_BLUR_BEHIND = 0x00000004;
        public static final int FLAG_TRANSLUCENT_STATUS = 0x04000000;
        public static final int FLAG_TRANSLUCENT_NAVIGATION = 0x08000000;
        public static final int FLAG_FORCE_NOT_FULLSCREEN = 0x00000800;
        public static final int FLAG_DRAWS_SYSTEM_BAR_BACKGROUNDS = 0x80000000;
        public static final int FLAG_HARDWARE_ACCELERATED = 0x01000000;
        public static final int FLAG_LAYOUT_INSET_DECOR = 0x00010000;
        public static final int FLAG_ALT_FOCUSABLE_IM = 0x00020000;
        public static final int FLAG_IGNORE_CHEEK_PRESSES = 0x00008000;
        public static final int FLAG_WATCH_OUTSIDE_TOUCH = 0x00040000;
        public static final int FLAG_SHOW_WHEN_LOCKED = 0x00080000;
        public static final int FLAG_DISMISS_KEYGUARD = 0x00400000;
        public static final int FLAG_TURN_SCREEN_ON = 0x00200000;

        public static final int TYPE_APPLICATION = 2;
        public static final int TYPE_APPLICATION_ATTACHED_DIALOG = 1001;
        public static final int TYPE_APPLICATION_PANEL = 1000;
        public static final int TYPE_APPLICATION_SUB_PANEL = 1002;
        public static final int TYPE_PHONE = 2002;
        public static final int TYPE_SYSTEM_ALERT = 2003;
        public static final int TYPE_POPUP = 1000;
        public static final int TYPE_KEYGUARD_DIALOG = 2009;

        public int x;
        public int y;
        public int type;
        public int flags;
        public int gravity;
        public int softInputMode;
        public int windowAnimations;
        public float alpha = 1.0f;
        public float dimAmount = 1.0f;
        public float horizontalMargin;
        public float verticalMargin;
        public int format = -1;
        public int memoryType;
        public String token;
        public String packageName;
        public int width = -1;
        public int height = -1;

        public LayoutParams() {
            super(-2, -2);
        }

        public LayoutParams(int w, int h) {
            super(w, h);
        }

        public LayoutParams(int w, int h, int type, int flags, int format) {
            super(w, h);
            this.type = type;
            this.flags = flags;
            this.format = format;
        }

        public LayoutParams(int w, int h, int xpos, int ypos, int type, int flags, int format) {
            super(w, h);
            this.x = xpos;
            this.y = ypos;
            this.type = type;
            this.flags = flags;
            this.format = format;
        }

        public LayoutParams(ViewGroup.LayoutParams p) {
            super(p);
        }

        public void setTitle(CharSequence title) {}

        public void setTitle(CharSequence title, boolean titleCenter) {}

        public String getTitle() {
            return null;
        }

        public static String debugString(int gravity) {
            return String.valueOf(gravity);
        }
    }
}
