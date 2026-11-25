include(FetchContent)

# Pin official godot-cpp to exact Godot 4.4.1-stable tag (SPEC.md Section 0).
set(GODOTCPP_USE_HOT_RELOAD ON CACHE BOOL "" FORCE)
if(CMAKE_BUILD_TYPE STREQUAL "Debug")
    set(GODOTCPP_TARGET "template_debug" CACHE STRING "" FORCE)
else()
    set(GODOTCPP_TARGET "template_release" CACHE STRING "" FORCE)
endif()

FetchContent_Declare(
    godot_cpp
    GIT_REPOSITORY https://github.com/godotengine/godot-cpp.git
    GIT_TAG godot-4.4.1-stable
    GIT_SHALLOW TRUE
)
FetchContent_MakeAvailable(godot_cpp)

add_library(sim_bridge_gdext SHARED
    src/register_types.cpp
    src/greybox_asset_factory.cpp
    src/asset_manifest_loader.cpp
    src/terrain_chunk_builder.cpp
    src/sim_bridge_node.cpp
)

target_include_directories(sim_bridge_gdext PRIVATE
    ${CMAKE_CURRENT_SOURCE_DIR}/src
)

# Mark third-party godot-cpp headers as SYSTEM so strict -Wall -Wextra -Werror
# checks our own sim_bridge_gdext sources without failing on godot-cpp template internals.
get_target_property(IH_GODOT_CPP_INC godot-cpp INTERFACE_INCLUDE_DIRECTORIES)
if(IH_GODOT_CPP_INC)
    target_include_directories(sim_bridge_gdext SYSTEM PRIVATE ${IH_GODOT_CPP_INC})
endif()

target_link_libraries(sim_bridge_gdext PRIVATE
    core_sim
    godot::cpp
)

# Strict zero-warning discipline on sim_bridge_gdext sources.
target_compile_options(sim_bridge_gdext PRIVATE
    -Wall
    -Wextra
    -Werror
    -Wno-unused-parameter
)

if(ANDROID)
    # M04 arm64-v8a 16KB ELF page alignment requirement (NDK r28b+, targetSdk 36).
    if(CMAKE_BUILD_TYPE STREQUAL "Debug")
        set(IH_GDEXT_OUTPUT_NAME "iron_horizon_gdext.android.template_debug.arm64")
    else()
        set(IH_GDEXT_OUTPUT_NAME "iron_horizon_gdext.android.template_release.arm64")
    endif()
    target_link_options(sim_bridge_gdext PRIVATE
        "-Wl,-z,max-page-size=16384"
        "-Wl,-z,common-page-size=16384"
    )
elseif(WIN32)
    set(IH_GDEXT_OUTPUT_NAME "iron_horizon_sim_bridge.windows.x86_64")
elseif(APPLE)
    set(IH_GDEXT_OUTPUT_NAME "iron_horizon_sim_bridge.macos.universal")
else()
    set(IH_GDEXT_OUTPUT_NAME "iron_horizon_sim_bridge.linux.x86_64")
endif()

set_target_properties(sim_bridge_gdext PROPERTIES
    OUTPUT_NAME "${IH_GDEXT_OUTPUT_NAME}"
    LIBRARY_OUTPUT_DIRECTORY "${CMAKE_SOURCE_DIR}/godot_client/bin"
    RUNTIME_OUTPUT_DIRECTORY "${CMAKE_SOURCE_DIR}/godot_client/bin"
)
