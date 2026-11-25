#pragma once

#include <fstream>
#include <sstream>
#include <string>

#include "iron_horizon/world/sim_world.hpp"

namespace iron_horizon::sim::test_helpers {

inline std::string ReadTextFile(const std::string& rel_path) {
    const std::string full_path = std::string(IRON_HORIZON_SOURCE_DIR) + "/" + rel_path;
    std::ifstream ifs(full_path);
    std::ostringstream oss;
    oss << ifs.rdbuf();
    return oss.str();
}

inline bool LoadVerticalSliceData(SimWorld& world, std::string& err) {
    const std::string bm = ReadTextFile("data/balance_matrix.json");
    if (bm.empty()) {
        err = "failed to read data/balance_matrix.json";
        return false;
    }
    if (!world.LoadBalanceMatrixJson(bm, err)) {
        return false;
    }
    const std::string fp = ReadTextFile("data/factions/vertical_slice_mini.json");
    if (fp.empty()) {
        err = "failed to read data/factions/vertical_slice_mini.json";
        return false;
    }
    if (!world.LoadFactionPackJson(fp, err)) {
        return false;
    }
    return world.Registry().ValidateAll(err);
}

inline void MakeFlatPassableMap(TerrainGrid& terrain) {
    TilePacked4B tile{};
    tile.SetPassabilityMask(kPassGround | kPassAmphibious | kPassBuildable);
    tile.SetElevation(1U);
    for (int32_t y = 0; y < terrain.Height(); ++y) {
        for (int32_t x = 0; x < terrain.Width(); ++x) {
            terrain.SetTile(x, y, tile);
        }
    }
    terrain.RecomputeAllClearance();
}

}  // namespace iron_horizon::sim::test_helpers
