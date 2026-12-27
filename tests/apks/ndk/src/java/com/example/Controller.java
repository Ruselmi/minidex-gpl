package java.com.example;

/** An app class in a {@code java.} package, which ART loads and HotSpot's loaders refuse
 * (react-native-keyboard-controller's are in {@code java.com.reactnativekeyboardcontroller}). */
public class Controller {
    public static String name() {
        return new Controller() { }.getClass().getSuperclass() == Controller.class ? "loaded" : "?";
    }
}
