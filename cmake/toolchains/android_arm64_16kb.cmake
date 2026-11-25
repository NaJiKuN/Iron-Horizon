# IRON HORIZON: TACTICAL COMMAND
# CMake Toolchain for Android arm64-v8a with 16KB ELF Page Alignment (NDK r28b+, API 26+)
#
# Usage:
#   cmake -B build-android-arm64 -G Ninja \
#     -DCMAKE_BUILD_TYPE=Release \
#     -DCMAKE_TOOLCHAIN_FILE=cmake/toolchains/android_arm64_16kb.cmake \
#     -DIRON_HORIZON_BUILD_TESTS=OFF \
#     -DIRON_HORIZON_BUILD_GDEXT=ON

if(DEFINED ENV{ANDROID_NDK_HOME} AND EXISTS "$ENV{ANDROID_NDK_HOME}")
    set(IH_ANDROID_NDK "$ENV{ANDROID_NDK_HOME}")
elseif(DEFINED ANDROID_NDK AND EXISTS "${ANDROID_NDK}")
    set(IH_ANDROID_NDK "${ANDROID_NDK}")
else()
    message(FATAL_ERROR
        "ANDROID_NDK_HOME is not set or does not exist. "
        "Android arm64-v8a 16KB ELF cross-compilation requires Android NDK r28b+ (28.1+).")
endif()

set(IH_NDK_TOOLCHAIN "${IH_ANDROID_NDK}/build/cmake/android.toolchain.cmake")
if(NOT EXISTS "${IH_NDK_TOOLCHAIN}")
    message(FATAL_ERROR "NDK toolchain file not found at: ${IH_NDK_TOOLCHAIN}")
endif()

# Enforce NDK r28b+ (version >= 28.1) for guaranteed 16KB page-size Bionic/LLD alignment.
if(EXISTS "${IH_ANDROID_NDK}/source.properties")
    file(STRINGS "${IH_ANDROID_NDK}/source.properties" IH_NDK_PROPS REGEX "^Pkg\\.Revision")
    if(IH_NDK_PROPS)
        string(REGEX REPLACE "^Pkg\\.Revision[ \t]*=[ \t]*" "" IH_NDK_REV "${IH_NDK_PROPS}")
        if(IH_NDK_REV VERSION_LESS "28.1")
            message(FATAL_ERROR
                "Android NDK r28b+ (28.1+) is required for 16KB ELF alignment; found NDK ${IH_NDK_REV} at ${IH_ANDROID_NDK}.")
        endif()
    endif()
endif()

# Canonical SPEC.md Section 0 Android parameters
set(ANDROID_ABI "arm64-v8a" CACHE STRING "Target Android ABI" FORCE)
set(ANDROID_PLATFORM "android-26" CACHE STRING "Minimum Android API level" FORCE)
set(ANDROID_STL "c++_shared" CACHE STRING "Android C++ STL" FORCE)
set(ANDROID_SUPPORT_FLEXIBLE_PAGE_SIZES ON CACHE BOOL "Enable Android 15/16 16KB flexible page sizes" FORCE)

# Strictly enforce 16KB (0x4000) ELF PT_LOAD alignment on all shared libraries & executables.
set(IH_16KB_LINKER_FLAGS "-Wl,-z,max-page-size=16384 -Wl,-z,common-page-size=16384")
set(CMAKE_SHARED_LINKER_FLAGS_INIT "${CMAKE_SHARED_LINKER_FLAGS_INIT} ${IH_16KB_LINKER_FLAGS}")
set(CMAKE_MODULE_LINKER_FLAGS_INIT "${CMAKE_MODULE_LINKER_FLAGS_INIT} ${IH_16KB_LINKER_FLAGS}")
set(CMAKE_EXE_LINKER_FLAGS_INIT "${CMAKE_EXE_LINKER_FLAGS_INIT} ${IH_16KB_LINKER_FLAGS}")

include("${IH_NDK_TOOLCHAIN}")
