package android.view;

public class GestureDetector {
    public GestureDetector(android.content.Context p0, android.view.GestureDetector.OnGestureListener p1) {}
    public boolean onTouchEvent(android.view.MotionEvent p0) { return false; }
    public static class OnGestureListener {
    }
    public static class SimpleOnGestureListener {
        public SimpleOnGestureListener() {}
        public boolean onDoubleTap(android.view.MotionEvent p0) { return false; }
        public boolean onFling(android.view.MotionEvent p0, android.view.MotionEvent p1, float p2, float p3) { return false; }
        public boolean onSingleTapUp(android.view.MotionEvent p0) { return false; }
    }
}
