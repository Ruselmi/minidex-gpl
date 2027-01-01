import android.app.Activity;
import android.content.Context;
import android.content.ContextWrapper;
import android.content.Intent;
import android.content.MutableContextWrapper;
import android.util.AttributeSet;
import android.view.LayoutInflater;
import android.view.View;
import android.view.ViewGroup;
import android.view.ViewParent;
import android.view.ViewStub;
import android.view.ViewTreeObserver;
import android.widget.Button;
import android.widget.FrameLayout;
import android.widget.LinearLayout;
import android.widget.PopupWindow;
import android.widget.TextView;

public class FrameworkExpand5 {
    static class F1 implements LayoutInflater.Factory {
        public View onCreateView(String name, Context context, AttributeSet attrs) {
            if (name.equals("Custom")) {
                return new TextView(context);
            }
            return null;
        }
    }

    static class F2 implements LayoutInflater.Factory2 {
        public View onCreateView(View parent, String name, Context context, AttributeSet attrs) {
            if (name.equals("Custom2")) {
                return new Button(context);
            }
            return null;
        }

        public View onCreateView(String name, Context context, AttributeSet attrs) {
            return null;
        }
    }

    static class GL implements ViewTreeObserver.OnGlobalLayoutListener {
        int count;

        public void onGlobalLayout() {
            count++;
        }
    }

    static class SC implements ViewTreeObserver.OnScrollChangedListener {
        int count;

        public void onScrollChanged() {
            count++;
        }
    }

    static class PD implements ViewTreeObserver.OnPreDrawListener {
        boolean allow = true;

        public boolean onPreDraw() {
            return allow;
        }
    }

    static class DR implements ViewTreeObserver.OnDrawListener {
        int count;

        public void onDraw() {
            count++;
        }
    }

    static class Dismiss implements PopupWindow.OnDismissListener {
        int count;

        public void onDismiss() {
            count++;
        }
    }

    static String show(Object o) {
        return o == null ? "null" : o.toString();
    }

    public static void main(String[] args) {
        Activity a = new Activity();
        LayoutInflater li = a.getLayoutInflater();
        System.out.println(li != null);
        System.out.println(li == a.getLayoutInflater());
        System.out.println(li.getContext() == a);
        System.out.println(li.getFactory() == null);
        System.out.println(li.getFactory2() == null);

        F1 f1 = new F1();
        li.setFactory(f1);
        System.out.println(li.getFactory() == f1);
        System.out.println(li.getFactory2() == null);
        System.out.println(li.createView("Custom", null) instanceof TextView);
        System.out.println(li.createView("TextView", null) instanceof TextView);
        System.out.println(li.createView("android.widget.Button", null) instanceof Button);
        System.out.println(li.createView("NoSuchView", null) == null);

        FrameLayout other = new FrameLayout(a);
        LayoutInflater clone = li.cloneInContext(other.getContext());
        System.out.println(clone != li);
        System.out.println(clone.getContext() == other.getContext());
        System.out.println(clone.getFactory() == f1);

        F2 f2 = new F2();
        li.setFactory2(f2);
        System.out.println(li.getFactory2() == f2);
        System.out.println(li.getFactory() == f2);
        System.out.println(li.createView("Custom2", null) instanceof Button);
        System.out.println(li.createView("LinearLayout", null) instanceof LinearLayout);
        System.out.println(li.createView("RelativeLayout", null) instanceof android.widget.RelativeLayout);
        System.out.println(li.createView("ViewStub", null) instanceof ViewStub);

        View bare = li.inflate(1, null);
        System.out.println(bare instanceof FrameLayout);
        FrameLayout root = new FrameLayout(a);
        View attached = li.inflate(1, root, true);
        System.out.println(attached == root);
        System.out.println(root.getChildCount());
        View detached = li.inflate(1, root, false);
        System.out.println(detached != root);
        System.out.println(root.getChildCount());

        ContextWrapper cw = new ContextWrapper(a);
        System.out.println(cw.getBaseContext() == a);
        System.out.println(cw.getPackageName());
        System.out.println(cw.getResources() != null);
        System.out.println(cw.getSystemService(Context.LAYOUT_INFLATER_SERVICE) != null);
        Context b = new Context();
        MutableContextWrapper mcw = new MutableContextWrapper(a);
        System.out.println(mcw.getBaseContext() == a);
        mcw.setBaseContext(b);
        System.out.println(mcw.getBaseContext() == b);

        FrameLayout vg = new FrameLayout(a);
        TextView child = new TextView(a);
        child.setText("kid");
        vg.addView(child);
        System.out.println(vg.getChildCount());
        System.out.println(child.getParent() == vg);
        System.out.println(vg.getParent() == null);
        ViewParent vp = vg;
        System.out.println(vp.isLayoutRequested());
        System.out.println(vp.getParent() == null);
        System.out.println(vp.onStartNestedScroll(child, vg, 0));
        System.out.println(vp.onNestedFling(child, 1.0f, 2.0f, true));
        vp.requestLayout();
        vp.requestDisallowInterceptTouchEvent(true);
        System.out.println(vg.getContext() == a);
        System.out.println(a.findViewById(1) == null);

        View vv = new View(a);
        ViewTreeObserver vt = vv.getViewTreeObserver();
        System.out.println(vt == vv.getViewTreeObserver());
        System.out.println(vt.isAlive());
        GL gl = new GL();
        SC sc = new SC();
        PD pd = new PD();
        DR dr = new DR();
        vt.addOnGlobalLayoutListener(gl);
        vt.addOnScrollChangedListener(sc);
        vt.addOnPreDrawListener(pd);
        vt.addOnDrawListener(dr);
        System.out.println(vt.getGlobalLayoutListenerCount());
        System.out.println(vt.getScrollChangedListenerCount());
        System.out.println(vt.getPreDrawListenerCount());
        System.out.println(vt.getDrawListenerCount());
        vt.dispatchOnGlobalLayout();
        vt.dispatchOnScrollChanged();
        System.out.println(vt.dispatchOnPreDraw());
        pd.allow = false;
        System.out.println(vt.dispatchOnPreDraw());
        vt.dispatchOnDraw();
        System.out.println(gl.count + ":" + sc.count + ":" + dr.count);
        vt.removeOnGlobalLayoutListener(gl);
        vt.removeGlobalOnLayoutListener(gl);
        vt.removeOnScrollChangedListener(sc);
        vt.removeOnPreDrawListener(pd);
        vt.removeOnDrawListener(dr);
        System.out.println(vt.getGlobalLayoutListenerCount());
        System.out.println(vt.getScrollChangedListenerCount());
        System.out.println(vt.getPreDrawListenerCount());
        System.out.println(vt.getDrawListenerCount());

        ViewStub stub = new ViewStub(a);
        stub.setLayoutResource(7);
        stub.setInflatedId(42);
        System.out.println(stub.getLayoutResource());
        System.out.println(stub.getInflatedId());
        stub.setLayoutInflater(li);
        System.out.println(stub.getLayoutInflater() == li);
        View inflated = stub.inflate();
        System.out.println(inflated != null);
        System.out.println(inflated.getId());

        PopupWindow pw = new PopupWindow(a, null, 0);
        TextView popupChild = new TextView(a);
        pw.setContentView(popupChild);
        System.out.println(pw.getContentView() == popupChild);
        pw.setWidth(100);
        pw.setHeight(50);
        System.out.println(pw.getWidth() + ":" + pw.getHeight());
        pw.setFocusable(true);
        pw.setTouchable(true);
        pw.setOutsideTouchable(true);
        pw.setClippingEnabled(true);
        pw.setInputMethodMode(PopupWindow.INPUT_METHOD_NEEDED);
        System.out.println(pw.getInputMethodMode());
        pw.setOverlapAnchor(true);
        System.out.println(pw.getOverlapAnchor());
        pw.setWindowLayoutType(3);
        System.out.println(pw.getWindowLayoutType());
        pw.setAnimationStyle(9);
        System.out.println(pw.getAnimationStyle());
        System.out.println(pw.getBackground() == null);
        System.out.println(pw.getMaxAvailableHeight(popupChild, 0));
        System.out.println(pw.isShowing());
        Dismiss d = new Dismiss();
        pw.setOnDismissListener(d);
        pw.showAsDropDown(popupChild, 1, 2);
        System.out.println(pw.isShowing());
        pw.update(popupChild, 0, 0, 100, 50);
        pw.dismiss();
        System.out.println(pw.isShowing());
        System.out.println(d.count);
        PopupWindow pw2 = new PopupWindow(popupChild, 10, 20, true);
        pw2.showAtLocation(popupChild, 1, 2, 3);
        System.out.println(pw2.isShowing());
        pw2.setTouchInterceptor(null);
        pw2.setIsClippedToScreen(true);
        pw2.setTouchModal(false);
        pw2.setEnterTransition(null);
        pw2.setExitTransition(null);
        pw2.setEpicenterBounds(new android.graphics.Rect());
        pw2.dismiss();

        a.setResult(5);
        System.out.println(a.getResultCode());
        a.setResult(7, new Intent());
        System.out.println(a.getResultCode());
        System.out.println(a.getResultIntent() != null);
        a.startActivityForResult(new Intent(), 3);
        a.startActivityForResult(new Intent(), 4, null);
        System.out.println(a.requestWindowFeature(1));
        System.out.println(a.getTitle() == null);
        a.setTitle("Title");
        System.out.println(show(a.getTitle()));
        System.out.println(a.getApplication() != null);
        System.out.println(a.isDestroyed());
        a.overridePendingTransition(0, 0);
        a.setTheme(0);
        a.setRequestedOrientation(0);
        a.setFinishOnTouchOutside(true);
        a.closeOptionsMenu();
        a.openOptionsMenu();
        a.invalidateOptionsMenu();
        a.reportFullyDrawn();
        a.onBackPressed();
        a.onTrimMemory(0);
        a.onUserInteraction();
        a.onUserLeaveHint();
        a.onRestart();
        a.onPostCreate(null);
        a.onPostResume();
        a.onNewIntent(new Intent());
        a.onActivityResult(0, 0, null);
        System.out.println(a.shouldShowRequestPermissionRationale("p"));
        System.out.println(a.isChangingConfigurations());
        System.out.println(a.isChild());
        System.out.println(a.isInMultiWindowMode());
        View touchView = new View(a);
        System.out.println(touchView.getOnTouchListener() == null);
        System.out.println(a.isFinishing());
        a.finish();
        System.out.println(a.isFinishing());
        END("end");
    }

    static void END(String s) {
        System.out.println(s);
    }
}
