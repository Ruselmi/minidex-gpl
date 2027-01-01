#include <dlfcn.h>
#include <stdio.h>

int main(int argc, char **argv) {
    if (argc < 2) {
        fprintf(stderr, "usage: jniprobe <lib.so>\n");
        return 2;
    }
    void *h = dlopen(argv[1], RTLD_NOW);
    if (!h) {
        fprintf(stderr, "dlopen: %s\n", dlerror());
        return 1;
    }
    int (*add)(int, int) = (int (*)(int, int))dlsym(h, "probe_add");
    int (*onload)(void *, void *) = (int (*)(void *, void *))dlsym(h, "JNI_OnLoad");
    if (!add) {
        fprintf(stderr, "dlsym probe_add failed: %s\n", dlerror());
        return 2;
    }
    printf("probe_add=%d\n", add(2, 3));
    if (onload) {
        printf("JNI_OnLoad=0x%x\n", onload(0, 0));
    }
    return 0;
}
