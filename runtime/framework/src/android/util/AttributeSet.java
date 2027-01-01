package android.util;

public interface AttributeSet {
    int getAttributeCount();

    int getAttributeNameResource(int index);

    String getAttributeValue(String namespace, String name);

    String getAttributeValue(int index);

    String getAttributeName(int index);

    String getAttributeNamespace(int index);

    int getAttributeIntValue(String namespace, String name, int defaultValue);

    int getAttributeIntValue(int index, int defaultValue);

    boolean getAttributeBooleanValue(String namespace, String name, boolean defaultValue);

    boolean getAttributeBooleanValue(int index, boolean defaultValue);

    float getAttributeFloatValue(String namespace, String name, float defaultValue);

    int getAttributeResourceValue(String namespace, String name, int defaultValue);

    String getClassAttribute();

    String getIdAttribute();

    String getPositionDescription();

    int getStyleAttribute();
}
