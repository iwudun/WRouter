#!/usr/bin/env bash
# WRouter Linux RPM 冒烟测试 (20261102_01 P2-7: 纯后端交付; P10: 无界面/browser 退场).
#
# 在 Rocky Linux 8 容器内执行, 验证 RPM 的安装 / 启动 / 卸载。
# 零本机影响 —— 所有操作在 Docker 隔离环境中。
#
# 交付形态 (P10): 单 musl 静态二进制 (wr-backend) + systemd 用户单元 + 能力契约;
# 不内置 Web 控制台 (无前端 SPA / 无 /api/wr/session / 无 --serve-ui), 管理面只提供 HTTP API。
#
# 用法:
#   packaging/smoke-test-linux.sh                    # 检查 dist/ 中的最新 RPM
#   packaging/smoke-test-linux.sh /path/to/dist      # 指定产物目录

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(cd "$SCRIPT_DIR/.." && pwd)"
DIST_DIR="${1:-$PROJECT_ROOT/dist}"
IMAGE="${2:-rockylinux:8}"

echo "[smoke-test-linux] Dist dir: $DIST_DIR"
echo "[smoke-test-linux] Image: $IMAGE"

# 查找最新 RPM (rpmbuild 命名: wrouter-<version>-<release>.<arch>.rpm)
RPM_FILE=$(ls -t "$DIST_DIR"/*.rpm 2>/dev/null | head -1 || true)

echo "[smoke-test-linux] RPM: ${RPM_FILE:-(none found)}"

if [ -z "$RPM_FILE" ]; then
  echo "[smoke-test-linux] FAIL: No RPM found in $DIST_DIR"
  exit 1
fi

RPM_NAME=$(basename "$RPM_FILE")
RPM_SIZE=$(stat -c%s "$RPM_FILE" 2>/dev/null || stat -f%z "$RPM_FILE" 2>/dev/null)
echo "  Size: $((RPM_SIZE / 1024 / 1024)) MB"

# 相对路径 → 绝对路径(docker -v 只接受绝对路径)
case "$RPM_FILE" in
  /*|[A-Za-z]:/*) ;;
  *) RPM_FILE="$(cd "$(dirname "$RPM_FILE")" && pwd)/$(basename "$RPM_FILE")" ;;
esac

# Git Bash → Windows 路径
if command -v cygpath &>/dev/null; then
  RPM_FILE="$(cygpath -w "$RPM_FILE" | sed 's/\\/\//g')"
fi

echo ""
echo "=== RPM Smoke Test: $RPM_NAME ==="

# 在容器内测试
docker run --rm -v "$RPM_FILE:/tmp/wrouter.rpm:ro" "$IMAGE" bash -c '
  set -euo pipefail
  FAIL=0
  step() { echo ""; echo "=== $1 ==="; }
  ok()   { echo "  PASS: $1"; }
  bad()  { echo "  FAIL: $1"; FAIL=1; }

  step "1. Installing RPM..."
  # 纯后端包无 GUI 依赖 → 直接 rpm 安装即可 (无需 dnf 解析依赖)。
  rpm -ivh --nodeps /tmp/wrouter.rpm 2>&1 | tail -3
  rpm -qa | grep -i "^wrouter" >/dev/null 2>&1 && ok "package installed" || bad "package not installed"

  step "2. Verifying RPM contents (headless backend only)"
  rpm -qpl /tmp/wrouter.rpm | head -20
  echo "  --- forbidden payload scan ---"
  if rpm -qpl /tmp/wrouter.rpm | grep -Ei "electron|webkit|mesa|\.so\.|gtk|libX11|chromium|frontend/"; then
    bad "RPM contains GUI/web-console/shared-library payload"
  else
    ok "no GUI/web-console/shared-library payload"
  fi

  step "3. Checking single binary (musl static) + unit + no web console"
  [ -x /usr/bin/wr-backend ] && ok "/usr/bin/wr-backend installed (executable)" \
    || bad "/usr/bin/wr-backend missing or not executable"
  # 静态性判定:rockylinux:8 精简镜像无 file 命令 → 用 ldd(静态二进制报
  # "not a dynamic executable")。
  # 注意:ldd 对静态二进制 exit 1 → 不能直接进管道(pipefail 会判失败),
  # 先捕获输出再匹配。
  LDD_OUT=$(ldd /usr/bin/wr-backend 2>&1 || true)
  if echo "$LDD_OUT" | grep -q "not a dynamic executable"; then
    ok "binary is statically linked (no glibc dependency)"
  elif command -v file &>/dev/null && file /usr/bin/wr-backend | grep -q "statically linked"; then
    ok "binary is statically linked (no glibc dependency)"
  else
    bad "binary is NOT statically linked: ${LDD_OUT}"
  fi
  [ -f /usr/share/wrouter/contracts/wrouter-capabilities.json ] \
    && ok "capabilities contract present" \
    || bad "capabilities contract missing"
  [ -e /usr/share/wrouter/frontend ] \
    && bad "frontend SPA directory still shipped" \
    || ok "no bundled frontend SPA directory"
  SERVICE_FILE=/usr/lib/systemd/user/wrouter.service
  [ -f "$SERVICE_FILE" ] && ok "systemd user unit installed: $SERVICE_FILE" \
    || bad "$SERVICE_FILE not installed"
  grep -q "/usr/bin/wr-backend serve" "$SERVICE_FILE" \
    && ok "ExecStart points at /usr/bin/wr-backend" \
    || bad "ExecStart does not point at /usr/bin/wr-backend: $(grep ExecStart "$SERVICE_FILE" || true)"
  grep -q "WROUTER_FRONTEND_DIR\|WROUTER_SERVE_UI\|--serve-ui" "$SERVICE_FILE" \
    && bad "unit still references removed web console settings" \
    || ok "unit has no web console settings"
  grep -q "WROUTER_CAPABILITIES_FILE=/usr/share/wrouter/contracts/wrouter-capabilities.json" "$SERVICE_FILE" \
    && ok "unit sets WROUTER_CAPABILITIES_FILE" \
    || bad "unit missing WROUTER_CAPABILITIES_FILE"

  step "4. Backend binary runs (--version)"
  /usr/bin/wr-backend --version

  step "5. Headless management API (no web console)"
  DATA_DIR=/tmp/wrouter-smoke-data
  rm -rf "$DATA_DIR"
  WROUTER_WEB_PORT=34622 WROUTER_GATEWAY_PORT=34611 \
  WROUTER_CAPABILITIES_FILE=/usr/share/wrouter/contracts/wrouter-capabilities.json \
    /usr/bin/wr-backend serve --host 127.0.0.1 --data-dir "$DATA_DIR" >/tmp/wr.log 2>&1 &
  WR_PID=$!
  # 等管理面就绪
  READY=0
  for _ in $(seq 1 40); do
    if curl -fsS http://127.0.0.1:34622/api/v1/health >/dev/null 2>&1; then READY=1; break; fi
    sleep 0.5
  done
  [ "$READY" = "1" ] && ok "management health ok (127.0.0.1:34622)" || { bad "management health check failed"; tail -20 /tmp/wr.log; }

  if [ "$READY" = "1" ]; then
    # 浏览器控制台退场：根路径是 JSON 404，不是 SPA index.html
    ROOT=$(curl -s http://127.0.0.1:34622/ 2>/dev/null)
    case "$ROOT" in
      *"\"detail\""*"Not Found"*) ok "GET / returns JSON 404 (no bundled web console)" ;;
      *) bad "GET / unexpected response (got: ${ROOT:0:120})" ;;
    esac
    # session 端点随静态托管一并移除
    SESSION=$(curl -s http://127.0.0.1:34622/api/wr/session 2>/dev/null)
    case "$SESSION" in
      *"\"detail\""*"Not Found"*) ok "/api/wr/session removed (404)" ;;
      *) bad "/api/wr/session still reachable (got: ${SESSION:0:120})" ;;
    esac
    # 能力契约来自随包文件（reliability 只在契约文件里，内联 fallback 没有）
    CAPS=$(curl -s http://127.0.0.1:34622/api/v1/capabilities 2>/dev/null)
    case "$CAPS" in
      *"\"reliability\""*) ok "capabilities served from packaged contract" ;;
      *) bad "capabilities missing packaged-contract marker" ;;
    esac
    # 管理 API 鉴权：无令牌 401；带令牌可调 RPC
    UNAUTH=$(curl -s -o /dev/null -w "%{http_code}" http://127.0.0.1:34622/api/v1/status 2>/dev/null || true)
    [ "$UNAUTH" = "401" ] && ok "management API rejects missing token (401)" || bad "missing token status=${UNAUTH}"
    TOKEN=$(cat "$DATA_DIR/auth_token" 2>/dev/null || true)
    if [ -n "$TOKEN" ]; then
      RPC=$(curl -s -X POST http://127.0.0.1:34622/api/wr/rpc \
        -H "x-wrouter-web-auth: $TOKEN" -H "content-type: application/json" \
        -d "{\"method\":\"getAppInfo\",\"args\":[]}" 2>/dev/null)
      case "$RPC" in
        *"\"ok\":true"*) ok "authenticated RPC getAppInfo ok" ;;
        *) bad "authenticated RPC failed (got: ${RPC:0:160})" ;;
      esac
    else
      bad "auth_token missing in data dir"
    fi
  fi

  step "6. Removing RPM"
  PKG_NAME=$(rpm -qf /usr/bin/wr-backend --qf "%{name}\n" 2>/dev/null || echo wrouter)
  rpm -e "$PKG_NAME" 2>&1 | tail -3
  if [ -f "$SERVICE_FILE" ]; then
    bad "$SERVICE_FILE still present after rpm -e"
  else
    ok "systemd unit removed with the package"
  fi
  [ -x /usr/bin/wr-backend ] && bad "/usr/bin/wr-backend still present after rpm -e" \
    || ok "/usr/bin/wr-backend removed"
  [ -e /usr/share/wrouter/frontend ] && bad "frontend SPA still present after rpm -e" \
    || ok "no frontend SPA after rpm -e"

  step "7. Verifying user data retained"
  [ -d "$DATA_DIR" ] && ok "user data dir retained ($DATA_DIR)" || bad "user data dir missing"

  # 停掉后台后端
  kill "$WR_PID" 2>/dev/null || true

  echo ""
  if [ "$FAIL" = "0" ]; then
    echo "RPM SMOKE PASS"
  else
    echo "RPM SMOKE FAIL"
    exit 1
  fi
' 2>&1 | sed "s/^/  /"

echo ""
echo "[smoke-test-linux] PASS"
