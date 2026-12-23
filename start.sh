#!/bin/bash
set -e

# 启动容器内置 SSH 服务（便于本地测试连接）
if command -v service >/dev/null 2>&1; then
    service ssh start || true
fi

# 启动 Rust Web Terminal 服务
exec /app/web-terminal
