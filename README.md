# CP Online Judge

Online Judge viết bằng Rust, dùng `isolate` để sandbox code người dùng.

## Tính năng

- ✅ Chấm C, C++, Rust (Python đang phát triển)
- ✅ 9 verdict: AC, WA, TLE, MLE, OLE, RTE, IR, CE, IE
- ✅ Sandbox qua [isolate](https://github.com/ioi/isolate) ([IOI](https://github.com/ioi))
- ✅ Multi-worker chấm song song (Postgres `SKIP LOCKED`)
- ✅ HTTP API (axum) + JWT auth
- ✅ Detect phần cứng (CPU P/E-core, RAM, nhiệt độ)

## Yêu cầu

- Rust ≥ 1.85
- Postgres 18+ (Docker hoặc native)
- [isolate](https://github.com/ioi/isolate)
- Linux ([isolate](https://github.com/ioi/isolate) cần namespace + cgroup)

## Cài đặt nhanh

```bash
git clone https://github.com/cp-online-judge/online-judge.git
cd online-judge

# 1. Env
cp .env.example .env
# Sửa .env: đổi JWT_SECRET, password DB

# 2. Postgres
docker compose up -d

# 3. Build
cargo build --release

# 4. Cài isolate (cần sudo)
sudo ./scripts/install.sh

# 5. Chạy server (terminal 1)
./target/release/cpoj serve

# 6. Chạy worker (terminal 2, cần sudo)
sudo ./target/release/cpoj worker 4
Sử dụng
bash
# Register
curl -X POST http://127.0.0.1:8080/api/auth/register \
  -H "Content-Type: application/json" \
  -d '{"username":"alice","email":"alice@test.com","password":"secret123"}'

# Login
TOKEN=$(curl -s -X POST http://127.0.0.1:8080/api/auth/login \
  -H "Content-Type: application/json" \
  -d '{"username":"alice","password":"secret123"}' | jq -r '.token')

# Submit
curl -X POST http://127.0.0.1:8080/api/submissions \
  -H "Authorization: Bearer $TOKEN" \
  -H "Content-Type: application/json" \
  -d '{"problem_slug":"a-plus-b","language":"cpp","source_code":"..."}'
Commands
bash
cpoj hw                # Hardware detection
cpoj judge             # Judge smoke test (cần sudo)
cpoj db                # DB smoke test
cpoj serve             # HTTP server :8080
cpoj worker [N]        # N worker chấm bài (cần sudo)
License
Apache License 2.0
