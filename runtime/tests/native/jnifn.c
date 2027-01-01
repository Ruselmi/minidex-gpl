/* SPDX-License-Identifier: GPL-3.0-or-later */
/* Minimal JNI natives for host jnirun / m5 / m6 tests and emulator probes.
 * Declares the JNI types by hand so it builds both with a host C compiler
 * (no JDK headers) and with the Android NDK clang (#include <jni.h> works
 * equally well, the ABI of the pointer arguments is identical).
 *
 * Only the part of JNINativeInterface_ used by the tests is laid out; the
 * padding arrays keep the field offsets matching jni.h (GetVersion = 4,
 * NewStringUTF = 167, GetStringUTFLength = 168, GetStringUTFChars = 169,
 * ReleaseStringUTFChars = 170, RegisterNatives = 215). */

typedef int jint;
typedef unsigned char jboolean;
typedef void *jobject;
typedef void *jstring;
typedef void *jclass;

typedef struct {
    const char *name;
    const char *signature;
    void *fnPtr;
} JNINativeMethod;

typedef const struct JNINativeInterface {
    void *reserved[4];
    jint (*GetVersion)(void *env);
    void *pad_5_to_166[162];
    jstring (*NewStringUTF)(void *env, const char *utf);
    jint (*GetStringUTFLength)(void *env, jstring s);
    const char *(*GetStringUTFChars)(void *env, jstring s, jboolean *isCopy);
    void (*ReleaseStringUTFChars)(void *env, jstring s, const char *chars);
    void *pad_171_to_214[44];
    jint (*RegisterNatives)(void *env, jclass c, const JNINativeMethod *methods, jint n);
} *JNIEnv;

/* ---- m5 env-free native ---- */

jint Java_com_example_m5_Probe_add(void *env, void *thiz, jint a, jint b) {
    (void)env;
    (void)thiz;
    return a + b;
}

jint JNI_OnLoad(void *vm, void *reserved) {
    (void)vm;
    (void)reserved;
    return 0x00010006;
}

/* ---- m6 VM dispatch natives ---- */

jint Java_com_example_m6_JniProbe_add(void *env, void *thiz, jint a, jint b) {
    (void)env;
    (void)thiz;
    return a + b;
}

/* Registered from Java_com_example_m6_JniProbe_registerNatives below; it has
 * no exported Java_* symbol, so a working RegisterNatives is required. */
static jint m6_sub_impl(void *env, void *thiz, jint a, jint b) {
    (void)env;
    (void)thiz;
    return a - b;
}

jint Java_com_example_m6_JniProbe_registerNatives(JNIEnv *env, jclass clazz) {
    JNINativeMethod methods[1];
    methods[0].name = "sub";
    methods[0].signature = "(II)I";
    methods[0].fnPtr = (void *)m6_sub_impl;
    return (*env)->RegisterNatives(env, clazz, methods, 1);
}

jstring Java_com_example_m6_JniProbe_greet(JNIEnv *env, void *thiz, jstring name) {
    const char *utf = (*env)->GetStringUTFChars(env, name, 0);
    char buf[256];
    int i = 0;
    const char *pre = "hello, ";
    while (*pre && i < 240) {
        buf[i++] = *pre++;
    }
    if (utf) {
        while (*utf && i < 250) {
            buf[i++] = *utf++;
        }
    }
    buf[i] = '\0';
    jstring out = (*env)->NewStringUTF(env, buf);
    if (utf) {
        (*env)->ReleaseStringUTFChars(env, name, utf);
    }
    (void)thiz;
    return out;
}
