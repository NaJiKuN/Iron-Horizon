cmake_minimum_required(VERSION 3.22)
project(iron_horizon LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)

# Pin archive output directory so build/libcore_sim.a has a deterministic CI path
set(CMAKE_ARCHIVE_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}")
set(CMAKE_LIBRARY_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}")
set(CMAKE_RUNTIME_OUTPUT_DIRECTORY "${CMAKE_BINARY_DIR}")

# ------------------------------------------------------------------------------
# 1. Isolated Vendored C Third-Party Library (lz4 + xxhash)
# Compiled WITHOUT -mgeneral-regs-only so vendor C code never conflicts with
# core_sim's strict GPR-only codegen gate. core_sim links against this target
# and includes non-inlined headers (NEVER XXH_INLINE_ALL).
# ------------------------------------------------------------------------------
add_library(core_sim_third_party STATIC
    third_party/lz4/lz4.c
    third_party/xxhash/xxhash.c
)
target_include_directories(core_sim_third_party
    PUBLIC
        "${CMAKE_CURRENT_SOURCE_DIR}/third_party/lz4"
        "${CMAKE_CURRENT_SOURCE_DIR}/third_party/xxhash"
)
target_compile_options(core_sim_third_party
    PRIVATE
        $<$<C_COMPILER_ID:GNU,Clang,AppleClang>:-Wall -Wextra -Werror>
)

# ------------------------------------------------------------------------------
# 2. Pure C++20 Deterministic Core Simulation Library (core_sim)
# Enforces PRIVATE -mgeneral-regs-only (Zero-FP hardware instruction ban) so
# downstream targets (core_sim_tests / GoogleTest / sim_bridge_gdext) can still
# compile with standard FP ABI.
# ------------------------------------------------------------------------------
add_library(core_sim STATIC
    core_sim/src/math/math_kernels.cpp
    core_sim/src/data/pure_int_json.cpp
    core_sim/src/serialization/lockstep_wire.cpp
)
target_include_directories(core_sim
    PUBLIC
        "${CMAKE_CURRENT_SOURCE_DIR}/core_sim/include"
)
target_link_libraries(core_sim
    PUBLIC
        core_sim_third_party
)
target_compile_options(core_sim
    PRIVATE
        $<$<CXX_COMPILER_ID:GNU,Clang,AppleClang>:-Wall -Wextra -Werror -Wpedantic -mgeneral-regs-only>
)

# ------------------------------------------------------------------------------
# 3. Unit Test Suite (core_sim_tests via GoogleTest)
# ------------------------------------------------------------------------------
option(IRON_HORIZON_BUILD_TESTS "Build core_sim_tests GoogleTest suite" ON)

if(IRON_HORIZON_BUILD_TESTS)
    enable_testing()

    find_package(GTest QUIET)
    if(NOT GTest_FOUND)
        if(EXISTS "/usr/src/googletest/CMakeLists.txt")
            add_subdirectory("/usr/src/googletest" "${CMAKE_BINARY_DIR}/googletest_build" EXCLUDE_FROM_ALL)
        else()
            include(FetchContent)
            FetchContent_Declare(
                googletest
                GIT_REPOSITORY https://github.com/google/googletest.git
                GIT_TAG v1.14.0
            )
            set(gtest_force_shared_crt ON CACHE BOOL "" FORCE)
            FetchContent_MakeAvailable(googletest)
        endif()
    endif()

    add_executable(core_sim_tests
        core_sim_tests/alloc_counter.cpp
        core_sim_tests/test_fixed64_trig_prng.cpp
        core_sim_tests/test_pure_int_json.cpp
        core_sim_tests/test_lockstep_wire.cpp
        core_sim_tests/test_third_party_codecs.cpp
    )
    target_link_libraries(core_sim_tests
        PRIVATE
            core_sim
            GTest::gtest_main
    )
    target_compile_options(core_sim_tests
        PRIVATE
            $<$<CXX_COMPILER_ID:GNU,Clang,AppleClang>:-Wall -Wextra -Werror>
    )

    include(GoogleTest)
    gtest_discover_tests(core_sim_tests)
endif()
