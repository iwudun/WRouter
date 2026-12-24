#!/usr/bin/env bash
# 把 scripts/build-linux-desktop.mjs 产出的 Linux 桌面 AppImage 打成 RPM（.el8，glibc 2.28 基线）。
#
# 前提：发行目录下已有 wrouter-desktop-<ver>-x86_64.AppImage，
#       本机 Docker 可拉取/运行共享构建镜像 wrouter-linux-builder:v2（禁止修改镜像）。
#
# 用法：
#   packaging/build-linux-desktop-rpm.sh                          # 默认 release-v<package.json 版本>
#   WROUTER_RELEASE_DIR=release-v0.3.2 packaging/build-linux-desktop-rpm.sh
#
# 环境变量：WROUTER_BUILDER_IMAGE 覆盖镜像（默认 wrouter-linux-builder:v2）。

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
# Git Bash → Docker Desktop（与 packaging/build-linux.sh 同一套路径转换）。
if command -v cygpath &>/dev/null; then
  SCRIPT_DIR="$(cygpath -w "$SCRIPT_DIR" 2>/dev/null | sed 's/\\/\//g' || echo "$SCRIPT_DIR")"
  PROJECT_ROOT="$(cygpath -w "$PROJECT_ROOT" 2>/dev/null | sed 's/\\/\//g' || echo "$PROJECT_ROOT")"
fi

IMAGE="${WROUTER_BUILDER_IMAGE:-wrouter-linux-builder:v2}"
if [[ -n "${WROUTER_RELEASE_DIR:-}" ]]; then
  RELEASE_DIR="$WROUTER_RELEASE_DIR"
else
  VERSION="$(sed -n 's/^[[:space:]]*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$PROJECT_ROOT/package.json" | head -1)"
  RELEASE_DIR="release-v${VERSION:-0.0.0}"
fi
DIST_DIR="$PROJECT_ROOT/build/dist/$RELEASE_DIR"
VERSION="$(sed -n 's/^[[:space:]]*"version"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' "$PROJECT_ROOT/package.json" | head -1)"

if [[ ! -d "$DIST_DIR" ]]; then
  echo "[build-linux-desktop-rpm] ERROR: dist dir not found: $DIST_DIR"
  exit 1
fi
APPIMAGE="$(find "$DIST_DIR" -maxdepth 1 -type f -name 'wrouter-desktop-*-x86_64.AppImage' | head -1)"
if [[ -z "$APPIMAGE" ]]; then
  echo "[build-linux-desktop-rpm] ERROR: missing wrouter-desktop-*-x86_64.AppImage in $DIST_DIR"
  echo "  run: node scripts/build-linux-desktop.mjs first"
  exit 1
fi

echo "[build-linux-desktop-rpm] image: $IMAGE"
echo "[build-linux-desktop-rpm] dist:  $DIST_DIR"
echo "[build-linux-desktop-rpm] appimage: $(basename "$APPIMAGE")"
echo "[build-linux-desktop-rpm] version: $VERSION"

MSYS_NO_PATHCONV=1 docker run --rm \
  -v "$PROJECT_ROOT:/build" \
  -v "$DIST_DIR:/build/dist" \
  -e "WROUTER_RPM_VERSION=$VERSION" \
  -u root \
  "$IMAGE" \
  bash -lc '
    set -euo pipefail
    export PATH="/usr/bin:/usr/sbin:/usr/local/bin:$PATH"

    APPIMAGE="$(find /build/dist -maxdepth 1 -type f -name "wrouter-desktop-*-x86_64.AppImage" | head -1)"
    if [ -z "$APPIMAGE" ]; then
      echo "[container] ERROR: desktop AppImage missing in /build/dist"
      exit 1
    fi

    rm -rf /tmp/desktop-src /tmp/rpmbuild-desktop /tmp/appimage-unpack
    mkdir -p /tmp/desktop-src /tmp/appimage-unpack /tmp/rpmbuild-desktop/{BUILD,BUILDROOT,RPMS,SOURCES,SPECS,SRPMS}
    cp "$APPIMAGE" /tmp/appimage-unpack/wrouter-desktop.AppImage
    chmod +x /tmp/appimage-unpack/wrouter-desktop.AppImage
    (cd /tmp/appimage-unpack && ./wrouter-desktop.AppImage --appimage-extract >/dev/null)
    cp -a /tmp/appimage-unpack/squashfs-root/. /tmp/desktop-src/

    rpmbuild -bb \
      --define "_topdir /tmp/rpmbuild-desktop" \
      --define "_wr_version ${WROUTER_RPM_VERSION}" \
      --define "_wr_stage /tmp/desktop-src" \
      /build/packaging/wrouter-desktop.spec

    cp /tmp/rpmbuild-desktop/RPMS/x86_64/*.rpm /build/dist/
    ls -la /build/dist/*.rpm
  '

echo "[build-linux-desktop-rpm] done."
ls -la "$DIST_DIR"/*.rpm
