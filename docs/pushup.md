# 撑住 · 每日俯卧撑打卡

`my-server` 平台下的第一个应用。前端为原生 HTML / CSS / JavaScript（无构建步骤），后端为 Rust（axum + SQLite/SQLCipher），通过平台统一导航栏与账号系统接入。

- 入口：`/pushup/`（应用中心首页为 `/`；平台认证共用 `/api/v1/auth`，撑住接口前缀为 `/api/pushup/v1`）。

- **今日**：一键打卡 / 撤销、每日目标（10–100，默认 30）。
- **记录**：月历补记 / 修改历史（个数 5–200）、按月汇总、每周节奏。
- **成就**：连续天数、最佳连续、累计数据、6 枚动态徽章。
- **后端**：多用户账号（Cookie 会话 + Argon2id）、SQLCipher 全库加密、refinery 迁移、乐观并发（版本冲突返回 409）、JSON API、同源托管前端。
- **前端**：保留原有动效与可访问性；乐观更新、失败回滚、断网提示、登录页与退出登录。

## 快速开始（开发）

环境要求：Rust 1.95+（edition 2024）、OpenSSL 开发库（Windows 需设置 `OPENSSL_DIR` 或 `OPENSSL_LIB_DIR` + `OPENSSL_INCLUDE_DIR`；Debian/Ubuntu 安装 `libssl-dev`）。

```bash
# 1. 本地开发配置（cookie_secure 设为 false 才能在 http://localhost 登录）
cp config-default.toml config.toml
# 编辑 config.toml：[security] cookie_secure = false

# 2. 创建用户（密码至少 8 位；也可用 MY_SERVER_PASSWORD 环境变量非交互传入）
cargo run -- user create alice --timezone Asia/Shanghai

# 3. 启动服务（首次启动若未提供 MY_SERVER_DB_KEY，会自动生成 data/db.key）
cargo run -- serve
# 打开 http://127.0.0.1:8080

# 测试（领域单测、加密/迁移测试、API 集成测试）
cargo test
```

> Windows 本地若没有系统 OpenSSL，可将 `Cargo.toml` 中 `deadpool-sqlite` 的 feature 改为
> `bundled-sqlcipher-vendored-openssl`（需要 Perl + MSVC 工具链），或参考 `rust-qt-bridge` 设置
> `OPENSSL_LIB_DIR` / `OPENSSL_INCLUDE_DIR`（本机已验证路径 `D:/Qtz/tools/OpenSSLv3/Win_x64`）。

## 配置

默认读取当前目录 `config.toml`（可由 `MY_SERVER_CONFIG` 指定路径），不存在时使用内置默认值。示例见 `config-default.toml`。

| 配置项 | 默认值 | 说明 |
| --- | --- | --- |
| `server.bind` | `127.0.0.1:8080` | 监听地址 |
| `server.static_dir` | `web` | 前端静态资源目录 |
| `database.path` | `data/my-server.db` | SQLCipher 加密数据库文件 |
| `database.key_file` | `data/db.key` | 密钥文件（`MY_SERVER_DB_KEY` 优先；文件权限需 0600，首次启动自动生成） |
| `database.pool_size` | `4` | 连接池大小（每个连接约 20MB 页缓存） |
| `database.auto_backup_before_migrate` | `true` | 检测到待应用迁移时先导出加密备份到 `backup_dir` |
| `security.cookie_secure` | `true` | HTTPS 部署保持 true；本地 http 开发设 false |
| `security.session_ttl_days` | `30` | 会话有效期 |
| `security.login_max_attempts` | `5` | 登录失败限速（窗口 `login_window_secs`，默认 300s） |
| `app.default_timezone` | `Asia/Shanghai` | 创建用户时的默认时区（决定「今天」与连续天数） |

常用环境变量覆盖：`MY_SERVER_CONFIG`、`MY_SERVER_BIND`、`MY_SERVER_STATIC_DIR`、`MY_SERVER_DB_PATH`、`MY_SERVER_DB_KEY`、`MY_SERVER_KEY_FILE`、`MY_SERVER_BACKUP_DIR`、`MY_SERVER_POOL_SIZE`、`MY_SERVER_COOKIE_SECURE`、`MY_SERVER_DEFAULT_TIMEZONE`。

## 命令行

```bash
my-server serve                 # 启动服务（默认子命令）
my-server migrate               # 打开数据库并执行迁移
my-server user create <name>    # 创建用户（交互输入密码）
my-server user passwd <name>    # 修改密码并吊销该用户所有会话
my-server db check              # 完整性检查
my-server db backup <out.db>    # 用 MY_SERVER_BACKUP_KEY 导出并校验加密备份
my-server db rekey              # 用 MY_SERVER_DB_KEY_NEW 轮换密钥（需先停服）
```

## 数据库加密与迁移

- **加密**：`deadpool-sqlite 0.14`（`bundled-sqlcipher`）+ Debian 系统 OpenSSL（动态链接 `libcrypto`，随 `apt` 获得安全更新）。SQLCipher 4 默认 AES-256-CBC + HMAC-SHA512；密钥用 `PRAGMA key` 以高熵口令注入，`Zeroizing<String>` 持有并自动清零。
- **连接配置**：每次 `interact` 先 `apply_key` 再 `configure`（WAL、NORMAL、busy_timeout=5s、foreign_keys=ON、temp_store=MEMORY、cache_size=-20000）。**不开启** `cipher_memory_security`（与 bundled 的 `SQLITE_ENABLE_MEMORY_MANAGEMENT` 冲突，可能导致写操作栈溢出）。
- **错误密钥**：先执行探针查询 `SELECT count(*) FROM sqlite_master`，通过 `ErrorCode::NotADatabase` 识别并提示「数据库密钥错误，或数据库文件已损坏」；绝不自动重建数据库。
- **迁移**：`refinery 0.10`，`sqls/V{n}__{name}.sql` 编译期嵌入（当前从 `V1__init.sql` 开始），版本与校验和记录在 `refinery_schema_history` 表；检测到待应用迁移时先自动导出加密备份，再事务化执行。
- **备份/换钥**：`MY_SERVER_BACKUP_KEY='...' my-server db backup backup.db` 导出独立密钥加密的副本并校验；`MY_SERVER_DB_KEY_NEW='...' my-server db rekey` 轮换主密钥（密钥文件模式会自动原子更新 `db.key`；环境变量模式需同步更新环境变量并重启）。

## Debian 13 部署

```bash
# 构建机
apt-get install -y build-essential pkg-config libssl-dev
cargo build --release

# 运行机
apt-get install -y libssl3t64 ca-certificates tzdata
useradd --system --home-dir /var/lib/my-server --shell /usr/sbin/nologin my-server
mkdir -p /opt/my-server /etc/my-server /var/lib/my-server
cp target/release/my-server /opt/my-server/
cp -r web /opt/my-server/
cp deploy/config.toml /etc/my-server/config.toml
cp deploy/my-server.service /etc/systemd/system/
chown my-server:my-server /var/lib/my-server
chmod 700 /var/lib/my-server
systemctl daemon-reload && systemctl enable --now my-server

# 创建用户（使用服务同样的配置）
sudo -u my-server MY_SERVER_CONFIG=/etc/my-server/config.toml /opt/my-server/my-server user create alice
```

- TLS 交给 Caddy / Nginx 反向代理，应用只监听 `127.0.0.1:8080`；`deploy/config.toml` 中 `cookie_secure = true`。
- 容器部署：`docker build -t my-server .`，挂载 `/var/lib/my-server`，通过环境变量 `MY_SERVER_DB_KEY` 注入密钥；镜像基于 `debian:13-slim`，运行期只依赖 `libssl3t64`。
- Tailscale 外网访问（服务器位于内网，无需公网 IP）：见 [`docs/deploy-debian-tailscale.md`](docs/deploy-debian-tailscale.md)。
- 定时备份示例（cron）：`MY_SERVER_BACKUP_KEY=... MY_SERVER_CONFIG=/etc/my-server/config.toml /opt/my-server/my-server db backup /backup/my-server-$(date +%F).db`，备份密钥与数据库分开存放。

## API 摘要（`/api/pushup/v1`）

| 方法 | 路径 | 说明 |
| --- | --- | --- |
| `POST` | `/api/v1/auth/login` | 登录，成功后设置 HttpOnly `my-server_session` Cookie |
| `POST` | `/api/v1/auth/logout` | 注销当前会话 |
| `GET` · `PATCH` | `/api/v1/auth/me` | 当前用户 / 更新时区 |
| `GET` | `/api/pushup/v1/snapshot` | 全量快照：`today / user / settings / records / derived`（连续天数、周、月、徽章等） |
| `PUT` | `/api/pushup/v1/records/{YYYY-MM-DD}` | `{ "reps": 30, "expectedVersion": null \| n }`，返回最新快照；版本不匹配 409 |
| `DELETE` | `/api/pushup/v1/records/{YYYY-MM-DD}?expectedVersion=n` | 删除打卡，返回最新快照 |
| `PATCH` | `/api/pushup/v1/settings` | `{ "dailyGoal": 40 }`，返回最新快照 |
| `GET` | `/api/pushup/v1/stats?month=YYYY-MM` | 任意月份汇总 |
| `GET` | `/api/pushup/v1/export` | 导出 JSON 数据 |

错误统一为 problem+json（`status / code / detail / errors / current`）；所有非 GET 请求校验 `Origin` / `Sec-Fetch-Site`；响应带 CSP、`nosniff`、`X-Frame-Options: DENY` 等安全头。详细设计见 [`docs/pushup-design.md`](../../docs/pushup-design.md)，平台结构与接入约定见根目录 [`README.md`](../../README.md)。

## 文件结构

```
├── Cargo.toml                 # Rust 后端依赖（axum / deadpool-sqlite / refinery / argon2 ...）
├── config-default.toml        # 平台默认配置示例
├── sqls/V1__init.sql          # 平台用户/会话表 + pushup 私有表（pushup_ 前缀）
├── src/
│   ├── main.rs                # CLI 入口（serve / migrate / user / db）
│   ├── api.rs                 # 平台路由组装与集成测试
│   ├── auth/                  # 平台统一账号、会话与认证 API
│   ├── apps/pushup/           # 撑住应用：domain / repository / service / api
│   ├── db/                    # SQLCipher 连接池、密钥加载、备份/换钥
│   └── middleware.rs          # 会话提取器、Origin 校验、安全头
├── web/
│   ├── index.html             # 应用中心首页
│   ├── shared/                # 通用导航栏与应用目录
│   └── pushup/                # 撑住前端（api.js / app.js / styles.css ...）
├── docs/pushup-design.md      # 应用设计与技术选型文档
├── docs/deploy-debian-tailscale.md
├── deploy/                    # Debian systemd 单元与配置示例
└── Dockerfile
```
