package android.view;

import android.content.Context;
import android.util.AttributeSet;

public class ViewStub extends View {
    private int layoutResource;
    private int inflatedId;
    private LayoutInflater inflater;

    public ViewStub(Context context) {
        super(context);
    }

    public ViewStub(Context context, AttributeSet attrs) {
        super(context, attrs);
    }

    public ViewStub(Context context, int layoutResource) {
        super(context);
        this.layoutResource = layoutResource;
    }

    public void setLayoutResource(int layoutResource) {
        this.layoutResource = layoutResource;
    }

    public int getLayoutResource() {
        return layoutResource;
    }

    public void setInflatedId(int inflatedId) {
        this.inflatedId = inflatedId;
    }

    public int getInflatedId() {
        return inflatedId;
    }

    public void setLayoutInflater(LayoutInflater inflater) {
        this.inflater = inflater;
    }

    public LayoutInflater getLayoutInflater() {
        return inflater;
    }

    @Override
    public void setVisibility(int visibility) {
        if (visibility != VISIBLE) {
            return;
        }
        super.setVisibility(visibility);
    }

    public View inflate() {
        View view = new android.widget.FrameLayout(getContext());
        view.setId(inflatedId != 0 ? inflatedId : getId());
        return view;
    }
}
