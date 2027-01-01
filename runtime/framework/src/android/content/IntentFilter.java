package android.content;

public class IntentFilter {
    private String[] actions = new String[0];
    private String[] categories = new String[0];

    public IntentFilter() {}

    public IntentFilter(String action) {
        addAction(action);
    }

    public IntentFilter(String action, String dataType) {
        addAction(action);
    }

    public void addAction(String action) {
        if (action == null) {
            return;
        }
        for (int i = 0; i < actions.length; i++) {
            if (action.equals(actions[i])) {
                return;
            }
        }
        String[] next = new String[actions.length + 1];
        for (int i = 0; i < actions.length; i++) {
            next[i] = actions[i];
        }
        next[actions.length] = action;
        actions = next;
    }

    public int countActions() {
        return actions.length;
    }

    public String getAction(int index) {
        if (index < 0 || index >= actions.length) {
            return null;
        }
        return actions[index];
    }

    public boolean hasAction(String action) {
        if (action == null) {
            return false;
        }
        for (int i = 0; i < actions.length; i++) {
            if (action.equals(actions[i])) {
                return true;
            }
        }
        return false;
    }

    public void addCategory(String category) {
        if (category == null) {
            return;
        }
        String[] next = new String[categories.length + 1];
        for (int i = 0; i < categories.length; i++) {
            next[i] = categories[i];
        }
        next[categories.length] = category;
        categories = next;
    }

    public int countCategories() {
        return categories.length;
    }

    public String getCategory(int index) {
        if (index < 0 || index >= categories.length) {
            return null;
        }
        return categories[index];
    }

    public boolean hasCategory(String category) {
        if (category == null) {
            return false;
        }
        for (int i = 0; i < categories.length; i++) {
            if (category.equals(categories[i])) {
                return true;
            }
        }
        return false;
    }

    public int countDataAuthorities() { return 0; }
    public int countDataPaths() { return 0; }
}
