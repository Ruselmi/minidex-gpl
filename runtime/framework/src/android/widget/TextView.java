package android.widget;

import android.content.Context;
import android.content.res.ColorStateList;
import android.content.res.Resources;
import android.graphics.Typeface;
import android.graphics.drawable.Drawable;
import android.text.Editable;
import android.text.InputFilter;
import android.text.TextPaint;
import android.text.TextUtils;
import android.text.TextWatcher;
import android.text.method.KeyListener;
import android.text.method.TransformationMethod;
import android.view.View;

public class TextView extends View {
    public interface OnEditorActionListener {
        boolean onEditorAction(TextView v, int actionId, android.view.KeyEvent event);
    }

    private String text = "";
    private String hintText = "";
    private int selectionStart;
    private int selectionEnd;
    protected boolean editable;
    private int maxLines = Integer.MAX_VALUE;
    private TextUtils.TruncateAt ellipsize;
    private final TextPaint paint = new TextPaint();
    private ColorStateList textColors;
    private ColorStateList hintTextColors;
    private ColorStateList compoundDrawableTintList;
    private int inputType;
    private int imeOptions;
    private int gravity;
    private float textSize = 14.0f;
    private Typeface typeface = Typeface.DEFAULT;
    private int currentTextColor = 0xff000000;
    private boolean horizontallyScrolling;
    private boolean includeFontPadding = true;
    private float lineSpacingMultiplier = 1.0f;
    private float lineSpacingExtra;
    private int minLines = 0;
    private int breakStrategy = 0;
    private int hyphenationFrequency = 0;
    private int autoSizeTextType = 0;
    private int autoSizeMinTextSize;
    private int autoSizeMaxTextSize;
    private int autoSizeStepGranularity = 1;
    private int[] autoSizeAvailableSizes = new int[0];
    private int maxWidth = Integer.MAX_VALUE;
    private int maxEms = -1;
    private int minEms = -1;
    private int firstBaselineToTopHeight;
    private int lastBaselineToBottomHeight;
    private boolean selected;
    private String privateImeOptions;
    private InputFilter[] filters = new InputFilter[0];
    private TransformationMethod transformation;
    private KeyListener keyListener;
    private OnEditorActionListener editorActionListener;
    private Drawable[] compoundDrawables = new Drawable[4];
    private Drawable[] compoundDrawablesRelative = new Drawable[4];
    private int compoundDrawablePadding;

    public TextView(Context context) {
        super(context);
    }

    public TextView(Context context, android.util.AttributeSet attrs) {
        super(context, attrs);
    }

    public TextView(Context context, android.util.AttributeSet attrs, int defStyleAttr) {
        super(context, attrs, defStyleAttr);
    }

    public TextView(Context context, int style) {
        super(context);
    }

    public void setText(String text) {
        String value = text == null ? "" : text;
        this.text = value;
        this.selectionStart = value.length();
        this.selectionEnd = value.length();
    }

    public void setText(CharSequence text) {
        setText(text == null ? "" : text.toString());
    }

    public void setText(CharSequence text, BufferType type) {
        setText(text == null ? "" : text.toString());
    }

    public void setText(int resid) {
        setText("");
    }

    public String getText() {
        return text;
    }

    public void setHint(CharSequence hint) {
        this.hintText = hint == null ? "" : hint.toString();
    }

    public void setHint(int resid) {
        this.hintText = "";
    }

    public CharSequence getHint() {
        return hintText;
    }

    public void selectAll() {
        this.selectionStart = 0;
        this.selectionEnd = text.length();
    }

    public void setSelection(int index) {
        int len = text.length();
        int pos = index < 0 ? 0 : (index > len ? len : index);
        this.selectionStart = pos;
        this.selectionEnd = pos;
    }

    public void setSelection(int start, int stop) {
        int len = text.length();
        int s = start < 0 ? 0 : (start > len ? len : start);
        int e = stop < 0 ? 0 : (stop > len ? len : stop);
        if (s > e) {
            int t = s;
            s = e;
            e = t;
        }
        this.selectionStart = s;
        this.selectionEnd = e;
    }

    public void replaceTextRange(int start, int end, String replacement) {
        int len = text.length();
        int s = start < 0 ? 0 : (start > len ? len : start);
        int e = end < s ? s : (end > len ? len : end);
        String mid = replacement == null ? "" : replacement;
        this.text = text.substring(0, s) + mid + text.substring(e);
        int cursor = s + mid.length();
        if (cursor > this.text.length()) {
            cursor = this.text.length();
        }
        this.selectionStart = cursor;
        this.selectionEnd = cursor;
    }

    public void performEditorAction(int actionId) {
        if (editorActionListener != null) {
            editorActionListener.onEditorAction(this, actionId, null);
        }
    }

    public CharSequence getTextSequence() {
        return text;
    }

    public int length() {
        return text.length();
    }

    public Editable getEditableText() {
        return null;
    }

    public void append(CharSequence text) {
        if (text != null) {
            append(text, 0, text.length());
        }
    }

    public void append(CharSequence text, int start, int end) {
        if (text != null && start >= 0 && end >= start && end <= text.length()) {
            this.text = this.text + text.toString().substring(start, end);
            this.selectionStart = this.text.length();
            this.selectionEnd = this.text.length();
        }
    }

    public void setSingleLine() {
        setSingleLine(true);
    }

    public void setSingleLine(boolean singleLine) {
        this.maxLines = singleLine ? 1 : Integer.MAX_VALUE;
    }

    public void setMaxLines(int maxlines) {
        this.maxLines = maxlines;
    }

    public int getMaxLines() {
        return maxLines;
    }

    public void setEllipsize(TextUtils.TruncateAt where) {
        this.ellipsize = where;
    }

    public TextUtils.TruncateAt getEllipsize() {
        return ellipsize;
    }

    public TextPaint getPaint() {
        return paint;
    }

    public void setTextColor(int color) {
        this.currentTextColor = color;
        this.textColors = ColorStateList.valueOf(color);
        paint.setColor(color);
    }

    public void setTextColor(ColorStateList colors) {
        this.textColors = colors;
        if (colors != null) {
            this.currentTextColor = colors.getDefaultColor();
            paint.setColor(this.currentTextColor);
        }
    }

    public ColorStateList getTextColors() {
        if (textColors == null) {
            textColors = ColorStateList.valueOf(currentTextColor);
        }
        return textColors;
    }

    public int getCurrentTextColor() {
        return currentTextColor;
    }

    public void setHintTextColor(int color) {
        this.hintTextColors = ColorStateList.valueOf(color);
    }

    public void setHintTextColor(ColorStateList colors) {
        this.hintTextColors = colors;
    }

    public ColorStateList getHintTextColors() {
        return hintTextColors;
    }

    public void setTextAppearance(Context context, int resId) {}

    public void setTextAppearance(int resId) {}

    public void setTextSize(float size) {
        this.textSize = size;
        paint.setTextSize(size);
    }

    public void setTextSize(int unit, float size) {
        this.textSize = size;
        paint.setTextSize(size);
    }

    public float getTextSize() {
        return textSize;
    }

    public void setGravity(int gravity) {
        this.gravity = gravity;
    }

    public int getGravity() {
        return gravity;
    }

    public void setTypeface(Typeface tf) {
        this.typeface = tf;
        paint.setTypeface(tf);
    }

    public void setTypeface(Typeface tf, int style) {
        if (tf != null) {
            this.typeface = Typeface.create(tf, style);
        } else {
            this.typeface = Typeface.defaultFromStyle(style);
        }
        paint.setTypeface(this.typeface);
    }

    public Typeface getTypeface() {
        return typeface;
    }

    public void setInputType(int type) {
        this.inputType = type;
    }

    public int getInputType() {
        return inputType;
    }

    public void setImeOptions(int imeOptions) {
        this.imeOptions = imeOptions;
    }

    public int getImeOptions() {
        return imeOptions;
    }

    public void setPrivateImeOptions(String type) {
        this.privateImeOptions = type;
    }

    public String getPrivateImeOptions() {
        return privateImeOptions;
    }

    public void setHorizontallyScrolling(boolean whether) {
        this.horizontallyScrolling = whether;
    }

    public boolean isHorizontallyScrollable() {
        return horizontallyScrolling;
    }

    public void setIncludeFontPadding(boolean includepad) {
        this.includeFontPadding = includepad;
    }

    public boolean getIncludeFontPadding() {
        return includeFontPadding;
    }

    public void setLineSpacing(float add, float mult) {
        this.lineSpacingExtra = add;
        this.lineSpacingMultiplier = mult;
    }

    public float getLineSpacingExtra() {
        return lineSpacingExtra;
    }

    public float getLineSpacingMultiplier() {
        return lineSpacingMultiplier;
    }

    public void setMinLines(int minlines) {
        this.minLines = minlines;
    }

    public int getMinLines() {
        return minLines;
    }

    public void setMaxWidth(int maxWidth) {
        this.maxWidth = maxWidth;
    }

    public int getMaxWidth() {
        return maxWidth;
    }

    public void setMaxEms(int maxems) {
        this.maxEms = maxems;
    }

    public int getMaxEms() {
        return maxEms;
    }

    public void setMinEms(int minems) {
        this.minEms = minems;
    }

    public int getMinEms() {
        return minEms;
    }

    public void setMinWidth(int minWidth) {
        this.maxWidth = minWidth;
    }

    public void setMinHeight(int minHeight) {
        super.setMinimumHeight(minHeight);
    }

    public int getLineCount() {
        if (text.length() == 0) {
            return 0;
        }
        int lines = 1;
        for (int i = 0; i < text.length(); i++) {
            if (text.charAt(i) == '\n') {
                lines++;
            }
        }
        return lines;
    }

    public void setBreakStrategy(int breakStrategy) {
        this.breakStrategy = breakStrategy;
    }

    public int getBreakStrategy() {
        return breakStrategy;
    }

    public void setHyphenationFrequency(int hyphenationFrequency) {
        this.hyphenationFrequency = hyphenationFrequency;
    }

    public int getHyphenationFrequency() {
        return hyphenationFrequency;
    }

    public void setFirstBaselineToTopHeight(int firstBaselineToTopHeight) {
        this.firstBaselineToTopHeight = firstBaselineToTopHeight;
    }

    public void setLastBaselineToBottomHeight(int lastBaselineToBottomHeight) {
        this.lastBaselineToBottomHeight = lastBaselineToBottomHeight;
    }

    public void setAutoSizeTextTypeWithDefaults(int autoSizeTextType) {
        this.autoSizeTextType = autoSizeTextType;
    }

    public int getAutoSizeTextType() {
        return autoSizeTextType;
    }

    public void setAutoSizeTextTypeUniformWithConfiguration(
            int autoSizeMinTextSize, int autoSizeMaxTextSize, int autoSizeStepGranularity, int unit) {
        this.autoSizeMinTextSize = autoSizeMinTextSize;
        this.autoSizeMaxTextSize = autoSizeMaxTextSize;
        this.autoSizeStepGranularity = autoSizeStepGranularity;
    }

    public void setAutoSizeTextTypeUniformWithPresetSizes(int[] presetSizes, int unit) {
        if (presetSizes == null) {
            this.autoSizeAvailableSizes = new int[0];
        } else {
            int[] copy = new int[presetSizes.length];
            for (int i = 0; i < copy.length; i++) {
                copy[i] = presetSizes[i];
            }
            this.autoSizeAvailableSizes = copy;
        }
    }

    public int[] getAutoSizeTextAvailableSizes() {
        int[] out = new int[autoSizeAvailableSizes.length];
        for (int i = 0; i < out.length; i++) {
            out[i] = autoSizeAvailableSizes[i];
        }
        return out;
    }

    public int getAutoSizeMinTextSize() {
        return autoSizeMinTextSize;
    }

    public int getAutoSizeMaxTextSize() {
        return autoSizeMaxTextSize;
    }

    public int getAutoSizeStepGranularity() {
        return autoSizeStepGranularity;
    }

    public void addTextChangedListener(TextWatcher watcher) {}

    public void removeTextChangedListener(TextWatcher watcher) {}

    public void setFilters(InputFilter[] filters) {
        this.filters = filters != null ? filters : new InputFilter[0];
    }

    public InputFilter[] getFilters() {
        return filters;
    }

    public void setTransformationMethod(TransformationMethod method) {
        this.transformation = method;
    }

    public TransformationMethod getTransformationMethod() {
        return transformation;
    }

    public void setKeyListener(KeyListener input) {
        this.keyListener = input;
    }

    public KeyListener getKeyListener() {
        return keyListener;
    }

    public void setOnEditorActionListener(OnEditorActionListener l) {
        this.editorActionListener = l;
    }

    public void setCompoundDrawables(Drawable left, Drawable top, Drawable right, Drawable bottom) {
        compoundDrawables[0] = left;
        compoundDrawables[1] = top;
        compoundDrawables[2] = right;
        compoundDrawables[3] = bottom;
    }

    public void setCompoundDrawablesRelative(Drawable start, Drawable top, Drawable end, Drawable bottom) {
        compoundDrawablesRelative[0] = start;
        compoundDrawablesRelative[1] = top;
        compoundDrawablesRelative[2] = end;
        compoundDrawablesRelative[3] = bottom;
    }

    public void setCompoundDrawablesWithIntrinsicBounds(
            Drawable left, Drawable top, Drawable right, Drawable bottom) {
        setCompoundDrawables(left, top, right, bottom);
    }

    public void setCompoundDrawablesRelativeWithIntrinsicBounds(
            Drawable start, Drawable top, Drawable end, Drawable bottom) {
        setCompoundDrawablesRelative(start, top, end, bottom);
    }

    public void setCompoundDrawablesWithIntrinsicBounds(int left, int top, int right, int bottom) {}

    public void setCompoundDrawablesRelativeWithIntrinsicBounds(int start, int top, int end, int bottom) {}

    public Drawable[] getCompoundDrawables() {
        Drawable[] out = new Drawable[4];
        for (int i = 0; i < 4; i++) {
            out[i] = compoundDrawables[i];
        }
        return out;
    }

    public Drawable[] getCompoundDrawablesRelative() {
        Drawable[] out = new Drawable[4];
        for (int i = 0; i < 4; i++) {
            out[i] = compoundDrawablesRelative[i];
        }
        return out;
    }

    public void setCompoundDrawablePadding(int pad) {
        compoundDrawablePadding = pad;
    }

    public int getCompoundDrawablePadding() {
        return compoundDrawablePadding;
    }

    public void setCompoundDrawableTintList(ColorStateList tint) {
        this.compoundDrawableTintList = tint;
    }

    public ColorStateList getCompoundDrawableTintList() {
        return compoundDrawableTintList;
    }

    public void setCompoundDrawableTintMode(android.graphics.PorterDuff.Mode tintMode) {}

    public android.graphics.PorterDuff.Mode getCompoundDrawableTintMode() {
        return null;
    }

    public int getCompoundPaddingLeft() {
        return getPaddingLeft();
    }

    public int getCompoundPaddingRight() {
        return getPaddingRight();
    }

    public int getCompoundPaddingTop() {
        return getPaddingTop();
    }

    public int getCompoundPaddingBottom() {
        return getPaddingBottom();
    }

    public int getTotalPaddingLeft() {
        return getCompoundPaddingLeft();
    }

    public int getTotalPaddingRight() {
        return getCompoundPaddingRight();
    }

    public void setSelected(boolean selected) {
        this.selected = selected;
        super.setSelected(selected);
    }

    public boolean isSelected() {
        return selected;
    }

    public int getOffsetForPosition(float x, float y) {
        return 0;
    }

    public void beginBatchEdit() {}

    public void endBatchEdit() {}

    public boolean onCheckIsTextEditor() {
        return editable;
    }

    public android.view.inputmethod.InputConnection onCreateInputConnection(
            android.view.inputmethod.EditorInfo outAttrs) {
        if (!editable) {
            return null;
        }
        if (outAttrs != null) {
            outAttrs.inputType = inputType;
            outAttrs.imeOptions = imeOptions;
            outAttrs.actionId = imeOptions & android.view.inputmethod.EditorInfo.IME_MASK_ACTION;
            outAttrs.hintText = hintText;
            outAttrs.initialSelStart = selectionStart;
            outAttrs.initialSelEnd = selectionEnd;
            if (getContext() != null) {
                outAttrs.packageName = getContext().getPackageName();
            }
        }
        return new android.view.inputmethod.BaseInputConnection(this, true);
    }

    public android.text.Layout getLayout() {
        return null;
    }

    public java.util.Locale getTextLocale() {
        return java.util.Locale.getDefault();
    }

    public void setTextLocale(java.util.Locale locale) {}

    public void setTextLocales(android.os.LocaleList locales) {}

    public float getLetterSpacing() {
        return 0f;
    }

    public void setLetterSpacing(float letterSpacing) {}

    public boolean setFontVariationSettings(String fontVariationSettings) {
        return false;
    }

    public int getSelectionEnd() {
        return selectionEnd;
    }

    public int getSelectionStart() {
        return selectionStart;
    }

    public android.view.ActionMode.Callback getCustomSelectionActionModeCallback() {
        return null;
    }

    public void setCustomSelectionActionModeCallback(android.view.ActionMode.Callback actionModeCallback) {}

    public android.text.TextDirectionHeuristic getTextDirectionHeuristic() {
        return null;
    }

    public android.text.PrecomputedText.Params getTextMetricsParams() {
        return null;
    }

    public android.view.textclassifier.TextClassifier getTextClassifier() {
        return null;
    }

    public void setTextClassifier(android.view.textclassifier.TextClassifier textClassifier) {}

    public int getLineBounds(int p0, android.graphics.Rect p1) { return 0; }
    public int getMinHeight() { return 0; }
    public int getMinWidth() { return 0; }
    public void onConfigurationChanged(android.content.res.Configuration p0) {}
    public void onLayout(boolean p0, int p1, int p2, int p3, int p4) {}
    public void onRestoreInstanceState(android.os.Parcelable p0) {}
    public void onTextChanged(java.lang.CharSequence p0, int p1, int p2, int p3) {}
    public void setAllCaps(boolean allCaps) {
        if (allCaps && text != null) {
            StringBuilder sb = new StringBuilder();
            for (int i = 0; i < text.length(); i++) {
                char c = text.charAt(i);
                if (c >= 'a' && c <= 'z') {
                    c = (char) (c - 32);
                }
                sb.append(c);
            }
            text = sb.toString();
        }
    }
    public void setEditableFactory(android.text.Editable.Factory p0) {}
    public static class BufferType {
    }
}
