/* SPDX-License-Identifier: GPL-3.0-or-later */
/* Minimal env-free JNI natives for host jnirun tests and emulator probes.
 * Declares the JNI types by hand so it builds both with a host C compiler
 * (no JDK headers) and with the Android NDK clang (#include <jni.h> works
 * equally well, the ABI of the pointer arguments is identical). */

typedef int jint;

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
