// Preloaded by ndk.sh: setlocale(category, "") finds xx_XX.UTF-8 (a decimal comma) under
// LOCALES, as on a host whose environment names such a locale.
#define _GNU_SOURCE
#include <dlfcn.h>
#include <locale.h>
#include <stdlib.h>
#include <string.h>

// Kept open: the app's sandbox hides LOCALES by the time the VM asks, and glibc then finds
// the loaded data again by its path.
__attribute__((constructor)) static void load(void) {
    setenv("LOCPATH", LOCALES, 1);
    newlocale(LC_NUMERIC_MASK, "xx_XX.UTF-8", (locale_t)0);
    unsetenv("LOCPATH");
}

char *setlocale(int category, const char *name) {
    char *(*real)(int, const char *) = (char *(*)(int, const char *))dlsym(RTLD_NEXT, "setlocale");
    if (!name || *name) return real(category, name);
    unsetenv("LD_PRELOAD"); // The programs the app runs can't see this library.
    setenv("LOCPATH", LOCALES, 1);
    char *got = real(LC_NUMERIC, "xx_XX.UTF-8");
    unsetenv("LOCPATH");
    if (!got || strcmp(localeconv()->decimal_point, ",") != 0) abort();
    return got;
}
