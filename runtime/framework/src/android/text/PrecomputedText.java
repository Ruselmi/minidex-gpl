package android.text;

public class PrecomputedText {
    public static class Params {
        public Params() {}

        public static class Builder {
            public Builder(CharSequence text) {}

            public Builder setTextDirection(TextDirectionHeuristic textDir) {
                return this;
            }

            public Builder setBreakStrategy(int breakStrategy) {
                return this;
            }

            public Builder setHyphenationFrequency(int hyphenationFrequency) {
                return this;
            }

            public Params build() {
                return new Params();
            }
        
    public Builder(android.text.TextPaint p0) {}
}
    
    public int getBreakStrategy() { return 0; }
    public int getHyphenationFrequency() { return 0; }
    public android.text.TextDirectionHeuristic getTextDirection() { return null; }
    public android.text.TextPaint getTextPaint() { return null; }
}
}
