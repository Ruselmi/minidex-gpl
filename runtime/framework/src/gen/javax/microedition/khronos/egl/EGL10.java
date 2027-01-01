package javax.microedition.khronos.egl;

public interface EGL10 {
    default boolean eglChooseConfig(javax.microedition.khronos.egl.EGLDisplay p0, int[] p1, javax.microedition.khronos.egl.EGLConfig[] p2, int p3, int[] p4) { return false; }
    default javax.microedition.khronos.egl.EGLContext eglCreateContext(javax.microedition.khronos.egl.EGLDisplay p0, javax.microedition.khronos.egl.EGLConfig p1, javax.microedition.khronos.egl.EGLContext p2, int[] p3) { return null; }
    default javax.microedition.khronos.egl.EGLSurface eglCreateWindowSurface(javax.microedition.khronos.egl.EGLDisplay p0, javax.microedition.khronos.egl.EGLConfig p1, java.lang.Object p2, int[] p3) { return null; }
    default boolean eglDestroyContext(javax.microedition.khronos.egl.EGLDisplay p0, javax.microedition.khronos.egl.EGLContext p1) { return false; }
    default boolean eglDestroySurface(javax.microedition.khronos.egl.EGLDisplay p0, javax.microedition.khronos.egl.EGLSurface p1) { return false; }
    default javax.microedition.khronos.egl.EGLDisplay eglGetDisplay(java.lang.Object p0) { return null; }
    default int eglGetError() { return 0; }
    default boolean eglInitialize(javax.microedition.khronos.egl.EGLDisplay p0, int[] p1) { return false; }
    default boolean eglMakeCurrent(javax.microedition.khronos.egl.EGLDisplay p0, javax.microedition.khronos.egl.EGLSurface p1, javax.microedition.khronos.egl.EGLSurface p2, javax.microedition.khronos.egl.EGLContext p3) { return false; }
    default boolean eglSwapBuffers(javax.microedition.khronos.egl.EGLDisplay p0, javax.microedition.khronos.egl.EGLSurface p1) { return false; }
    default boolean eglTerminate(javax.microedition.khronos.egl.EGLDisplay p0) { return false; }
}
