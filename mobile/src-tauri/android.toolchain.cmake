# The NDK's own toolchain with what the speech engine needs. The build script
# only recognises Android by exactly this file name. See .cargo/config.toml.
if("$ENV{NDK_HOME}" STREQUAL "")
  message(FATAL_ERROR "NDK_HOME has to name the Android NDK, see mobile/README.md")
endif()
if("$ENV{TARGET}" MATCHES "^aarch64")
  set(ANDROID_ABI arm64-v8a)
else()
  set(ANDROID_ABI x86_64)
endif()
# The same as minSdk in gen/android/app/build.gradle.kts.
set(ANDROID_PLATFORM android-26)
# Several libraries share it, so none of them may have its own.
set(ANDROID_STL c++_shared)
# One module for each kind of processor. The phone picks the best it can run.
set(GGML_CPU_ALL_VARIANTS ON CACHE BOOL "" FORCE)
include("$ENV{NDK_HOME}/build/cmake/android.toolchain.cmake")
