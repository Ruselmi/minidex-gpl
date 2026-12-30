package com.example.dexload;

/** Loaded through a loader whose parent sees only boot classes (see MainActivity). */
public class Isolated {
    public static String probe() {
        java.util.ArrayList<String> list = new java.util.ArrayList<>();
        list.add("isolated");
        android.os.Bundle bundle = new android.os.Bundle();
        bundle.putString("value", list.get(0));
        return bundle.getString("value") + " " + list.size();
    }
}
