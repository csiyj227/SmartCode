#!/usr/bin/env bash
# SmartCode 一键安装脚本
# 用法: curl -fsSL https://raw.githubusercontent.com/anthropics/smart-code/main/install.sh | bash

set -euo pipefail

REPO="anthropics/smart-code"
INSTALL_DIR="${INSTALL_DIR:-/usr/local/bin}"
BINARY_NAME="smart-code"

# 颜色输出
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
NC='\033[0m'

info() { echo -e "${GREEN}[INFO]${NC} $*"; }
warn() { echo -e "${YELLOW}[WARN]${NC} $*"; }
error() { echo -e "${RED}[ERROR]${NC} $*" >&2; exit 1; }

# 检测系统架构
detect_platform() {
    local os arch

    case "$(uname -s)" in
        Linux*)  os="linux" ;;
        Darwin*) os="macos" ;;
        MINGW*|MSYS*|CYGWIN*) os="windows" ;;
        *) error "不支持的操作系统: $(uname -s)" ;;
    esac

    case "$(uname -m)" in
        x86_64|amd64) arch="x86_64" ;;
        aarch64|arm64) arch="aarch64" ;;
        *) error "不支持的架构: $(uname -m)" ;;
    esac

    echo "${os}-${arch}"
}

# 获取最新版本号
get_latest_version() {
    if command -v curl &>/dev/null; then
        curl -fsSL "https://api.github.com/repos/${REPO}/releases/latest" | grep '"tag_name"' | sed -E 's/.*"v?([^"]+)".*/\1/'
    elif command -v wget &>/dev/null; then
        wget -qO- "https://api.github.com/repos/${REPO}/releases/latest" | grep '"tag_name"' | sed -E 's/.*"v?([^"]+)".*/\1/'
    else
        error "需要 curl 或 wget"
    fi
}

# 下载并安装
install() {
    local platform version artifact_name url tmp_dir

    platform=$(detect_platform)
    info "检测到平台: ${platform}"

    version=$(get_latest_version)
    info "最新版本: v${version}"

    artifact_name="${BINARY_NAME}-${platform}"
    url="https://github.com/${REPO}/releases/download/v${version}/${artifact_name}.tar.gz"

    info "下载: ${url}"
    tmp_dir=$(mktemp -d)
    trap 'rm -rf "${tmp_dir}"' EXIT

    if command -v curl &>/dev/null; then
        curl -fsSL "${url}" -o "${tmp_dir}/archive.tar.gz"
    else
        wget -q "${url}" -O "${tmp_dir}/archive.tar.gz"
    fi

    info "解压安装到 ${INSTALL_DIR}/"
    tar xzf "${tmp_dir}/archive.tar.gz" -C "${tmp_dir}"

    # 如果需要 sudo 权限
    if [ -w "${INSTALL_DIR}" ]; then
        mv "${tmp_dir}/${artifact_name}" "${INSTALL_DIR}/${BINARY_NAME}"
        chmod +x "${INSTALL_DIR}/${BINARY_NAME}"
    else
        warn "需要 sudo 权限写入 ${INSTALL_DIR}"
        sudo mv "${tmp_dir}/${artifact_name}" "${INSTALL_DIR}/${BINARY_NAME}"
        sudo chmod +x "${INSTALL_DIR}/${BINARY_NAME}"
    fi

    info "安装完成！"
    info "运行 '${BINARY_NAME}' 启动 SmartCode"
    echo
    "${INSTALL_DIR}/${BINARY_NAME}" --version 2>/dev/null || true
}

# 主入口
main() {
    info "SmartCode 安装脚本"
    echo

    # 检查是否已安装
    if command -v "${BINARY_NAME}" &>/dev/null; then
        local current_version
        current_version=$("${BINARY_NAME}" --version 2>/dev/null | head -1 || echo "unknown")
        warn "已安装 SmartCode: ${current_version}"
        warn "将覆盖安装..."
    fi

    install
}

main "$@"
