#!/usr/bin/env bash
set -euo pipefail

# IRON HORIZON: TACTICAL COMMAND — PixelForge MCP Launcher
# Starts the pixelforge-mcp server over stdio using Node.js >= 20 and GEMINI_API_KEY.

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
REPO_ROOT="$(cd "${SCRIPT_DIR}/.." && pwd)"

if [[ -z "${GEMINI_API_KEY:-}" && -f "${REPO_ROOT}/.env" ]]; then
    # Safely parse GEMINI_API_KEY from .env without executing arbitrary shell code
    while IFS='=' read -r key val; do
        [[ -z "$key" || "$key" =~ ^[[:space:]]*# ]] && continue
        key="${key//[[:space:]]/}"
        if [[ "$key" == "GEMINI_API_KEY" ]]; then
            val="${val%\"}"
            val="${val#\"}"
            val="${val%\'}"
            val="${val#\'}"
            export GEMINI_API_KEY="$val"
            break
        fi
    done < "${REPO_ROOT}/.env"
fi

if ! command -v node >/dev/null 2>&1 || ! command -v npx >/dev/null 2>&1; then
    echo "[ERROR] Node.js (>= 20) and npx are required to run pixelforge-mcp." >&2
    exit 1
fi

NODE_MAJOR="$(node -p "parseInt(process.versions.node.split('.')[0], 10)")"
if [[ "${NODE_MAJOR}" -lt 20 ]]; then
    echo "[ERROR] pixelforge-mcp requires Node.js >= 20 (detected v$(node -v))." >&2
    exit 1
fi

if [[ -z "${GEMINI_API_KEY:-}" ]]; then
    echo "[ERROR] GEMINI_API_KEY is not set. Export GEMINI_API_KEY or set it in .env (see .env.example)." >&2
    exit 1
fi

exec npx -y pixelforge-mcp@latest "$@"
