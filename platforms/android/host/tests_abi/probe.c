/* Sonda ABI: tamaños, alineaciones y offsets de las structs del
 * NDK que consume el host Rust. Compilar con el clang del NDK
 * para aarch64-linux-android33 y ejecutar en el teléfono físico;
 * los valores se contrastan con las aserciones de ffi.rs. */
#include <stddef.h>
#include <stdio.h>
#include <android/native_activity.h>
#include <android/native_window.h>
#include <android/rect.h>
#include <sys/timerfd.h>
#include <time.h>

int main(void) {
    printf("sizeof ANativeActivity=%zu align=%zu\n", sizeof(ANativeActivity), _Alignof(ANativeActivity));
    printf("off callbacks=%zu vm=%zu env=%zu clazz=%zu internal=%zu external=%zu sdk=%zu instance=%zu asset=%zu obb=%zu\n",
        offsetof(ANativeActivity, callbacks), offsetof(ANativeActivity, vm),
        offsetof(ANativeActivity, env), offsetof(ANativeActivity, clazz),
        offsetof(ANativeActivity, internalDataPath), offsetof(ANativeActivity, externalDataPath),
        offsetof(ANativeActivity, sdkVersion), offsetof(ANativeActivity, instance),
        offsetof(ANativeActivity, assetManager), offsetof(ANativeActivity, obbPath));
    printf("sizeof Callbacks=%zu align=%zu\n", sizeof(ANativeActivityCallbacks), _Alignof(ANativeActivityCallbacks));
    printf("off onStart=%zu onResume=%zu onSave=%zu onPause=%zu onStop=%zu onDestroy=%zu onFocus=%zu onWinC=%zu onWinR=%zu onWinRedraw=%zu onWinD=%zu onInputC=%zu onInputD=%zu onContent=%zu onConfig=%zu onLowMem=%zu\n",
        offsetof(ANativeActivityCallbacks, onStart), offsetof(ANativeActivityCallbacks, onResume),
        offsetof(ANativeActivityCallbacks, onSaveInstanceState), offsetof(ANativeActivityCallbacks, onPause),
        offsetof(ANativeActivityCallbacks, onStop), offsetof(ANativeActivityCallbacks, onDestroy),
        offsetof(ANativeActivityCallbacks, onWindowFocusChanged), offsetof(ANativeActivityCallbacks, onNativeWindowCreated),
        offsetof(ANativeActivityCallbacks, onNativeWindowResized), offsetof(ANativeActivityCallbacks, onNativeWindowRedrawNeeded),
        offsetof(ANativeActivityCallbacks, onNativeWindowDestroyed), offsetof(ANativeActivityCallbacks, onInputQueueCreated),
        offsetof(ANativeActivityCallbacks, onInputQueueDestroyed), offsetof(ANativeActivityCallbacks, onContentRectChanged),
        offsetof(ANativeActivityCallbacks, onConfigurationChanged), offsetof(ANativeActivityCallbacks, onLowMemory));
    printf("sizeof Buffer=%zu align=%zu off width=%zu height=%zu stride=%zu format=%zu bits=%zu reserved=%zu\n",
        sizeof(ANativeWindow_Buffer), _Alignof(ANativeWindow_Buffer),
        offsetof(ANativeWindow_Buffer, width), offsetof(ANativeWindow_Buffer, height),
        offsetof(ANativeWindow_Buffer, stride), offsetof(ANativeWindow_Buffer, format),
        offsetof(ANativeWindow_Buffer, bits), offsetof(ANativeWindow_Buffer, reserved));
    printf("sizeof ARect=%zu align=%zu off left=%zu top=%zu right=%zu bottom=%zu\n",
        sizeof(ARect), _Alignof(ARect), offsetof(ARect, left), offsetof(ARect, top),
        offsetof(ARect, right), offsetof(ARect, bottom));
    printf("sizeof itimerspec=%zu timespec=%zu CLOCK_MONOTONIC=%d TFD_NONBLOCK=%d TFD_CLOEXEC=%d\n",
        sizeof(struct itimerspec), sizeof(struct timespec), (int)CLOCK_MONOTONIC, TFD_NONBLOCK, TFD_CLOEXEC);
    return 0;
}
