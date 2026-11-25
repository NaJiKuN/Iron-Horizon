cmake_minimum_required(VERSION 3.22)
project(IronHorizonTacticalCommand VERSION 0.1.0 LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
set(CMAKE_CXX_EXTENSIONS OFF)
set(CMAKE_C_STANDARD 11)
set(CMAKE_C_STANDARD_REQUIRED ON)
set(CMAKE_EXPORT_COMPILE_COMMANDS ON)
set(CMAKE_POSITION_INDEPENDENT_CODE ON)

option(IRON_HORIZON_BUILD_TESTS "Build core_sim_tests GoogleTest suite" ON)
option(IRON_HORIZON_FETCH_GTEST "Force FetchContent for GoogleTest instead of find_package" OFF)
option(IRON_HORIZON_BUILD_GDEXT "Build Godot 4.4.1-stable GDExtension (sim_bridge_gdext)" ON)

# --- Audited Vendored Third-Party C Libraries (excluded from core_sim C++ clang-tidy checks) ---
add_library(ih_lz4 STATIC
    third_party/lz4/lz4.c
)
target_include_directories(ih_lz4 PUBLIC
    ${CMAKE_CURRENT_SOURCE_DIR}/third_party/lz4
)

add_library(ih_xxhash STATIC
    third_party/xxhash/xxhash.c
)
target_include_directories(ih_xxhash PUBLIC
    ${CMAKE_CURRENT_SOURCE_DIR}/third_party/xxhash
)

# --- Pure C++20 Deterministic Core Simulation Library ---
add_library(core_sim STATIC
    core_sim/src/math/lut_trig.cpp
    core_sim/src/data/pure_int_json.cpp
    core_sim/src/data/balance_matrix.cpp
    core_sim/src/data/faction_registry.cpp
    core_sim/src/traits/trait_registry.cpp
    core_sim/src/pathfinding/terrain_grid.cpp
    core_sim/src/pathfinding/chunked_hpa.cpp
    core_sim/src/pathfinding/lazy_flow_field.cpp
    core_sim/src/pathfinding/rvo_nonholonomic.cpp
    core_sim/src/combat/sensor_grid_4hz.cpp
    core_sim/src/combat/per_player_ghost_map.cpp
    core_sim/src/combat/airfield_fsm.cpp
    core_sim/src/combat/ballistics_384.cpp
    core_sim/src/serialization/split_sub_hasher.cpp
    core_sim/src/serialization/lz4_snapshot.cpp
    core_sim/src/serialization/lockstep_wire.cpp
    core_sim/src/serialization/visibility_command_gate.cpp
    core_sim/src/world/nav_sim_world.cpp
    core_sim/src/world/economy_production.cpp
    core_sim/src/world/sim_world.cpp
)

target_include_directories(core_sim PUBLIC
    ${CMAKE_CURRENT_SOURCE_DIR}/core_sim/include
)

target_link_libraries(core_sim PRIVATE
    ih_lz4
    ih_xxhash
)

target_compile_options(core_sim PRIVATE
    -Wall
    -Wextra
    -Werror
    -Wdouble-promotion
    -Wfloat-equal
    -fno-exceptions
)

set_target_properties(ih_lz4 ih_xxhash core_sim PROPERTIES
    C_VISIBILITY_PRESET hidden
    CXX_VISIBILITY_PRESET hidden
    VISIBILITY_INLINES_HIDDEN ON
)

if(IRON_HORIZON_BUILD_TESTS)
    enable_testing()

    if(NOT IRON_HORIZON_FETCH_GTEST)
        find_package(GTest CONFIG QUIET)
    endif()

    if(NOT TARGET GTest::gtest_main)
        include(FetchContent)
        FetchContent_Declare(
            googletest
            GIT_REPOSITORY https://github.com/google/googletest.git
            GIT_TAG v1.14.0
        )
        set(gtest_force_shared_crt ON CACHE BOOL "" FORCE)
        FetchContent_MakeAvailable(googletest)
    endif()

    add_executable(core_sim_tests
        core_sim_tests/test_fixed64_and_trig.cpp
        core_sim_tests/test_pure_int_json.cpp
        core_sim_tests/test_terrain_bridge_dam.cpp
        core_sim_tests/test_hpa_and_flow_field.cpp
        core_sim_tests/test_rvo_and_snapshot.cpp
        core_sim_tests/test_lockstep_wire.cpp
        core_sim_tests/test_m02_registry_and_balance.cpp
        core_sim_tests/test_m02_visibility_and_render.cpp
        core_sim_tests/test_m02_power_stealth_airfield.cpp
        core_sim_tests/test_m02_economy_and_battle.cpp
    )

    target_compile_definitions(core_sim_tests PRIVATE
        IRON_HORIZON_SOURCE_DIR="${CMAKE_CURRENT_SOURCE_DIR}"
    )

    target_link_libraries(core_sim_tests PRIVATE
        core_sim
        GTest::gtest_main
    )

    target_compile_options(core_sim_tests PRIVATE
        -Wall
        -Wextra
        -Werror
    )

    include(GoogleTest)
    gtest_discover_tests(core_sim_tests
        DISCOVERY_MODE PRE_TEST
    )
endif()

if(IRON_HORIZON_BUILD_GDEXT)
    add_subdirectory(sim_bridge_gdext)
endif()

