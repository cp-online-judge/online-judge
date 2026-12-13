#!/usr/bin/env bash
set -euo pipefail

# ============================================================
# 0. Khởi tạo
# ============================================================
SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"
ISOLATE_BIN="$PROJECT_ROOT/vendor/bin/isolate"
ENV_FILE="$PROJECT_ROOT/.env"
ENV_EXAMPLE="$PROJECT_ROOT/.env.example"

if [[ $EUID -ne 0 ]]; then
    echo "❌ Cần chạy bằng sudo: sudo $0" >&2
    exit 1
fi

if [[ -n "${SUDO_USER:-}" ]]; then
    REAL_USER="$SUDO_USER"
else
    REAL_USER="$USER"
fi

cd "$PROJECT_ROOT"

update_env_key() {
    local key="$1" value="$2" tmp
    tmp=$(mktemp)
    if grep -qE "^${key}=" "$ENV_FILE"; then
        awk -v k="$key" -v v="$value" \
            'BEGIN{FS=OFS="="} $1==k{print k"="v; next} {print}' \
            "$ENV_FILE" > "$tmp"
    else
        cp "$ENV_FILE" "$tmp"
        printf '%s=%s\n' "$key" "$value" >> "$tmp"
    fi
    chown "$REAL_USER:$REAL_USER" "$tmp"
    mv "$tmp" "$ENV_FILE"
    chmod 600 "$ENV_FILE"
}

# ============================================================
# 1. .env — copy nếu thiếu, prompt secret nếu còn placeholder
# ============================================================
echo "🔧 Kiểm tra .env..."

PG_PLACEHOLDER="change_me_strong_password"
JWT_PLACEHOLDER="change_me_64_char_random_hex_string_here_please_change_me"

if [[ ! -f "$ENV_FILE" ]]; then
    [[ -f "$ENV_EXAMPLE" ]] || { echo "   ❌ Thiếu $ENV_EXAMPLE" >&2; exit 1; }
    sudo -u "$REAL_USER" cp "$ENV_EXAMPLE" "$ENV_FILE"
    echo "   ✅ Đã tạo .env từ .env.example"
fi

CUR_PG=$(grep -E '^POSTGRES_PASSWORD=' "$ENV_FILE" | head -1 | cut -d= -f2- | tr -d '\r' || true)
CUR_JWT=$(grep -E '^JWT_SECRET=' "$ENV_FILE" | head -1 | cut -d= -f2- | tr -d '\r' || true)

NEED_PG=false
NEED_JWT=false
[[ "$CUR_PG" == "$PG_PLACEHOLDER" || -z "$CUR_PG" ]] && NEED_PG=true
[[ "$CUR_JWT" == "$JWT_PLACEHOLDER" || -z "$CUR_JWT" ]] && NEED_JWT=true

if ! $NEED_PG && ! $NEED_JWT; then
    echo "   ✅ POSTGRES_PASSWORD + JWT_SECRET đã set"
else
    BACKUP="$ENV_FILE.bak.$(date +%Y%m%d_%H%M%S)"
    sudo -u "$REAL_USER" cp "$ENV_FILE" "$BACKUP"
    echo "   💾 Backup: $(basename "$BACKUP")"

    if $NEED_PG; then
        NEW_PG=""
        if [[ -t 0 ]]; then
            read -rsp "   POSTGRES_PASSWORD mới (Enter = auto random): " NEW_PG
            echo
        fi
        [[ -z "$NEW_PG" ]] && NEW_PG=$(openssl rand -hex 24)
        update_env_key "POSTGRES_PASSWORD" "$NEW_PG"
        echo "   ✅ POSTGRES_PASSWORD đã cập nhật"
    fi

    if $NEED_JWT; then
        NEW_JWT=""
        if [[ -t 0 ]]; then
            read -rsp "   JWT_SECRET mới (Enter = auto random): " NEW_JWT
            echo
        fi
        [[ -z "$NEW_JWT" ]] && NEW_JWT=$(openssl rand -hex 32)
        update_env_key "JWT_SECRET" "$NEW_JWT"
        echo "   ✅ JWT_SECRET đã cập nhật"
    fi

    cat <<'TIP'
   ⚠️  Nếu Postgres container đã chạy với password CŨ:
       - Giữ data:  docker exec -u postgres oj-postgres psql -c "ALTER USER oj WITH PASSWORD 'MỚI';"
       - Reset hẳn: docker compose down -v && docker compose up -d  (MẤT DATA)
TIP
fi

# ============================================================
# 2. isolate
# ============================================================
echo ""
echo "🔧 Cài isolate..."

if [[ ! -f "$ISOLATE_BIN" ]]; then
    if [[ -f /usr/bin/isolate ]]; then
        install -d -m 755 "$PROJECT_ROOT/vendor/bin"
        cp /usr/bin/isolate "$ISOLATE_BIN"
    else
        echo "   ❌ Không có isolate trong vendor/ lẫn /usr/bin/" >&2
        exit 1
    fi
fi
install -m 4755 -o root -g root "$ISOLATE_BIN" /usr/bin/isolate
echo "   ✅ /usr/bin/isolate ($(/usr/bin/isolate --version 2>&1 | head -1))"

# ============================================================
# 3. user oj-judge
# ============================================================
echo ""
echo "🔧 User oj-judge..."
if ! id oj-judge &>/dev/null; then
    useradd --system --shell /usr/sbin/nologin --home /var/lib/oj-judge oj-judge
    echo "   ✅ Đã tạo"
else
    echo "   ℹ️  Đã tồn tại"
fi

# ============================================================
# 4. thư mục runtime
# ============================================================
echo ""
echo "🔧 Thư mục runtime..."
install -d -m 700 -o oj-judge -g oj-judge /var/lib/oj-judge
echo "   ✅ /var/lib/oj-judge"

# ============================================================
# 5. /etc/isolate
# ============================================================
echo ""
echo "🔧 /etc/isolate..."
if [[ -f /etc/isolate ]]; then
    BOX_ROOT=$(grep -E '^box_root' /etc/isolate | head -1 | awk -F= '{print $2}' | tr -d ' ')
    BOX_ROOT="${BOX_ROOT:-/var/local/lib/isolate}"
    echo "   ℹ️  Giữ cấu hình hiện tại (box_root=$BOX_ROOT)"
else
    BOX_ROOT="/var/local/lib/isolate"
    cat > /etc/isolate <<'CONF'
box_root = /var/local/lib/isolate
lock_root = /run/isolate
first_uid = 60000
first_gid = 60000
num_boxes = 1000
CONF
    chmod 644 /etc/isolate
    echo "   ✅ Đã tạo /etc/isolate (box_root=$BOX_ROOT)"
fi
install -d -m 700 -o oj-judge -g oj-judge "$BOX_ROOT"

# ============================================================
# 6. kernel features
# ============================================================
echo ""
echo "🔧 Kernel features..."
if [[ ! -f /sys/fs/cgroup/cgroup.controllers ]]; then
    echo "   ⚠️  Không có cgroups v2 — isolate sẽ không chạy" >&2
    exit 1
fi
echo "   ✅ cgroups v2: $(cat /sys/fs/cgroup/cgroup.controllers)"

# ============================================================
# 7. smoke test isolate
# ============================================================
echo ""
echo "🔧 Smoke test isolate..."
sudo -u oj-judge /usr/bin/isolate --cleanup --box-id=0 &>/dev/null || true
sudo -u oj-judge /usr/bin/isolate --init --box-id=0 &>/dev/null

RESULT_FULL=$(sudo -u oj-judge /usr/bin/isolate --run --box-id=0 -s -- /bin/echo "ok" 2>&1 || true)
RESULT="${RESULT_FULL%%$'\n'*}"
RESULT="${RESULT%$'\r'}"

sudo -u oj-judge /usr/bin/isolate --cleanup --box-id=0 &>/dev/null || true

if [[ "$RESULT" != "ok" ]]; then
    echo "   ❌ Smoke test fail: '$RESULT'" >&2
    echo "   Full output: '$RESULT_FULL'" >&2
    exit 1
fi
echo "   ✅ PASS"

# ============================================================
# 8. chrony — đồng bộ UTC, ≥2 source, offset <3s
# ============================================================
echo ""
echo "🔧 Chrony..."

if ! command -v chronyc &>/dev/null; then
    apt-get update -qq || true
    DEBIAN_FRONTEND=noninteractive apt-get install -y chrony || \
        echo "   ⚠️  Không cài được chrony — bỏ qua sync check"
fi

# Detect tên service: chrony (Debian/Ubuntu) hoặc chronyd (Fedora/RHEL)
SYNC_SVC=""
for svc in chrony chronyd systemd-timesyncd; do
    if systemctl list-unit-files 2>/dev/null | grep -qE "^${svc}\.service"; then
        SYNC_SVC="$svc"
        break
    fi
done

if [[ -n "$SYNC_SVC" ]]; then
    systemctl enable --now "$SYNC_SVC" >/dev/null 2>&1 || true
    echo "   ℹ️  service: $SYNC_SVC"
else
    echo "   ⚠️  Không tìm thấy unit chrony/chronyd" >&2
fi

if command -v chronyc &>/dev/null; then
    chronyc makestep 1.0 3 >/dev/null 2>&1 || true
    echo "   Đợi sync (tối đa 60s, dung sai ±3s)..."
    chronyc waitsync 60 3 0 1 >/dev/null 2>&1 || true

    SOURCES=$(chronyc sources 2>/dev/null | grep -cE '^\^[*+-]' || true)
    SOURCES=${SOURCES:-0}
    OFFSET=$(chronyc tracking 2>/dev/null \
        | grep -E 'Last offset' | head -1 | awk '{print $4}' | tr -d '+' || true)
    OFFSET="${OFFSET:-999}"

    if [[ "$SOURCES" -ge 2 ]] && awk -v o="$OFFSET" 'BEGIN{exit !(o < 3 && o > -3)}'; then
        echo "   ✅ Sync OK: $SOURCES sources, offset=${OFFSET}s"
    else
        echo "   ⚠️  Sync chưa đạt: sources=$SOURCES (cần ≥2), offset=${OFFSET}s (cần |x|<3s)"
        echo "      Debug: chronyc tracking && chronyc sources -v"
    fi
else
    echo "   ⚠️  chronyc không có — bỏ qua sync check"
fi

# ============================================================
# 9. systemd units — cpoj serve + worker
# ============================================================
echo ""
echo "🔧 Systemd units..."
CPOJ_BIN="$PROJECT_ROOT/target/release/cpoj"
if [[ ! -x "$CPOJ_BIN" ]]; then
    echo "   ⚠️  Chưa có $CPOJ_BIN — chạy 'cargo build --release' rồi chạy lại" >&2
    exit 1
fi

install -d -m 750 -o root -g oj-judge /etc/cpoj
install -m 640 -o root -g oj-judge "$ENV_FILE" /etc/cpoj/env
install -m 755 -o root -g root "$CPOJ_BIN" /usr/local/bin/cpoj

cat > /etc/systemd/system/cpoj.service <<'EOF'
[Unit]
Description=CP Online Judge - HTTP Server
After=network-online.target time-sync.target chronyd.service
Wants=network-online.target time-sync.target
Requires=chronyd.service

[Service]
Type=simple
User=oj-judge
Group=oj-judge
EnvironmentFile=/etc/cpoj/env
ExecStartPre=/usr/bin/chronyc waitsync 60 3 0 1
ExecStart=/usr/local/bin/cpoj serve
Restart=on-failure
RestartSec=3
SyslogIdentifier=cpoj-serve
NoNewPrivileges=true
ProtectHome=read-only
PrivateTmp=true

[Install]
WantedBy=multi-user.target
EOF

cat > /etc/systemd/system/cpoj-worker.service <<'EOF'
[Unit]
Description=CP Online Judge - Background Worker
After=network-online.target time-sync.target chronyd.service
Wants=network-online.target time-sync.target
Requires=chronyd.service

[Service]
Type=simple
User=root
Group=root
EnvironmentFile=/etc/cpoj/env
ExecStartPre=/usr/bin/chronyc waitsync 60 3 0 1
ExecStart=/usr/local/bin/cpoj worker 4
Restart=on-failure
RestartSec=3
SyslogIdentifier=cpoj-worker

[Install]
WantedBy=multi-user.target
EOF

chmod 644 /etc/systemd/system/cpoj.service /etc/systemd/system/cpoj-worker.service
systemctl daemon-reload
echo "   ✅ cpoj.service, cpoj-worker.service"

# ============================================================
# 10. Tổng kết
# ============================================================
echo ""
echo "🎉 Cài đặt hoàn tất!"
echo "   isolate  : /usr/bin/isolate"
echo "   user     : oj-judge"
echo "   chrony   : enabled"
echo "   cpoj     : /usr/local/bin/cpoj"
echo "   env      : /etc/cpoj/env"
echo "   systemd  : cpoj.service, cpoj-worker.service"
echo ""
echo "▶ Kích hoạt:  sudo systemctl enable --now cpoj cpoj-worker"
echo "▶ Xem log:    sudo journalctl -u cpoj -f"
echo "▶ Cập nhật:   cargo build --release && sudo install -m 755 target/release/cpoj /usr/local/bin/cpoj && sudo systemctl restart cpoj cpoj-worker"