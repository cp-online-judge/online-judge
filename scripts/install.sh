#!/usr/bin/env bash
# scripts/install.sh — Cài đặt isolate + cấu hình hệ thống cho OJ
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"
ISOLATE_BIN="$PROJECT_ROOT/vendor/bin/isolate"

# ---------- Kiểm tra quyền root ----------
if [[ $EUID -ne 0 ]]; then
    echo "❌ Cần chạy bằng sudo: sudo $0" >&2
    exit 1
fi

# ---------- 1. Cài binary isolate với setuid ----------
echo "🔧 Cài isolate vào /usr/bin/isolate (setuid root)..."
if [[ ! -f "$ISOLATE_BIN" ]]; then
    echo "❌ Không tìm thấy $ISOLATE_BIN" >&2
    echo "   Chạy trước: cp /usr/bin/isolate $ISOLATE_BIN" >&2
    exit 1
fi
install -m 4755 -o root -g root "$ISOLATE_BIN" /usr/bin/isolate
echo "   ✅ Đã cài: $(/usr/bin/isolate --version 2>&1 | head -1)"

# ---------- 2. Tạo user hệ thống cho OJ ----------
echo "🔧 Tạo user 'oj-judge'..."
if ! id oj-judge &>/dev/null; then
    useradd --system --shell /usr/sbin/nologin --home /var/lib/oj-judge oj-judge
    echo "   ✅ Đã tạo user oj-judge"
else
    echo "   ℹ️  User oj-judge đã tồn tại, bỏ qua"
fi

# ---------- 3. Tạo thư mục runtime ----------
echo "🔧 Tạo thư mục runtime..."
install -d -m 700 -o oj-judge -g oj-judge /var/lib/oj-judge
install -d -m 700 -o oj-judge -g oj-judge /var/local/lib/isolate
echo "   ✅ /var/lib/oj-judge, /var/local/lib/isolate"

# ---------- 4. Cấu hình /etc/isolate ----------
echo "🔧 Ghi cấu hình /etc/isolate..."
cat > /etc/isolate <<'ISOLATE_CONF'
# Cấu hình isolate cho OJ
box_root = /var/local/lib/isolate
lock_root = /run/isolate
first_uid = 60000
first_gid = 60000
num_boxes = 1000
ISOLATE_CONF
chmod 644 /etc/isolate
echo "   ✅ /etc/isolate"

# ---------- 5. Kiểm tra kernel features ----------
echo "🔧 Kiểm tra kernel features..."
if [[ ! -f /sys/fs/cgroup/cgroup.controllers ]]; then
    echo "   ⚠️  Không phát hiện cgroups v2 — isolate sẽ không chạy được!" >&2
    echo "   Thử: kernel parameter 'systemd.unified_cgroup_hierarchy=1'" >&2
    exit 1
fi
echo "   ✅ Cgroups v2: $(cat /sys/fs/cgroup/cgroup.controllers)"

# ---------- 6. Smoke test ----------
echo "🔧 Smoke test isolate..."
sudo -u oj-judge /usr/bin/isolate --init --box-id=0 &>/dev/null
RESULT=$(sudo -u oj-judge /usr/bin/isolate --run --box-id=0 -- /bin/echo "hello-oj" 2>&1)
sudo -u oj-judge /usr/bin/isolate --cleanup --box-id=0 &>/dev/null

if [[ "$RESULT" == "hello-oj" ]]; then
    echo "   ✅ Smoke test PASS"
else
    echo "   ❌ Smoke test FAIL: $RESULT" >&2
    exit 1
fi

echo ""
echo "🎉 Cài đặt hoàn tất!"
echo "   - isolate: /usr/bin/isolate (setuid root)"
echo "   - user   : oj-judge"
echo "   - config : /etc/isolate"
echo "   - box dir: /var/local/lib/isolate"
