package com.example.m6;

public class JniProbe {
    public static native int add(int a, int b);
    public static native String greet(String name);
    public static native void registerNatives();
    public static native int sub(int a, int b);

    public static void main(String[] args) {
        System.loadLibrary("m6jni");
        System.out.println("add=" + add(2, 3));
        registerNatives();
        System.out.println("sub=" + sub(9, 4));
        System.out.println("greet=" + greet("world"));
    }
}
