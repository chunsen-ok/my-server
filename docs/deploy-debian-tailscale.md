# Debian 13 部署 + Tailscale 外网访问

目标拓扑：`my-server` 只监听 `127.0.0.1:8080`，由同一台机器上的 Tailscale Serve 提供 HTTPS 入口，手机/电脑安装 Tailscale 并加入同一 tailnet 后即可在外网访问。无需公网 IP、端口映射或云服务器。

```
外网设备（已登录 Tailscale）
        │  HTTPS（Tailscale 加密隧道）
        ▼
my-server.tailxxxx.ts.net  ──tailscale serve──▶  127.0.0.1:8080 (my-server)
                                                    │
                                              SQLCipher 加密 SQLite
                                              /var/lib/my-server/my-server.db
```

> 注意区分：
> - **Tailscale Serve**（推荐）：只有 tailnet 内的设备能访问，自动签发 HTTPS 证书。
> - **Tailscale Funnel**：对公网所有人开放，不需要安装 Tailscale；除非确实要公开访问，否则不要开启。

---

## 1. 在 192.168.1.175 上部署后端

以下命令以 `root`/`sudo` 在 Debian 13.8 上执行。

### 1.1 系统依赖与构建

```bash
sudo apt-get update
sudo apt-get install -y build-essential pkg-config libssl-dev curl ca-certificates tzdata

# 若尚未安装 Rust：
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh
source "$HOME/.cargo/env"

# 在项目目录执行
cargo build --release
```

> 也可以直接在服务器上用 Docker 构建；或者本地 `cargo build --release` 后在 **Debian 13** 环境（或 `rust:1.97-trixie` 容器）内构建，避免 glibc 版本不一致。

### 1.2 目录、用户与配置

```bash
sudo useradd --system --home-dir /var/lib/my-server --shell /usr/sbin/nologin my-server || true
sudo mkdir -p /opt/my-server /etc/my-server /var/lib/my-server/backups
sudo chown -R my-server:my-server /var/lib/my-server
sudo chmod 700 /var/lib/my-server

sudo install -m 755 target/release/my-server /opt/my-server/my-server
sudo rm -rf /opt/my-server/web
sudo cp -r web /opt/my-server/web
sudo install -m 644 deploy/config.toml /etc/my-server/config.toml
```

`/etc/my-server/config.toml` 使用 `deploy/config.toml` 即可，其中关键项：

```toml
[server]
bind = "127.0.0.1:8080"          # 只监听本机，由 Tailscale Serve 反代
static_dir = "/opt/my-server/web"

[database]
path = "/var/lib/my-server/my-server.db"
key_file = "/var/lib/my-server/db.key"   # 首次启动自动生成，权限 600
backup_dir = "/var/lib/my-server/backups"

[security]
cookie_secure = true             # Tailscale Serve 提供 HTTPS，必须开启
```

### 1.3 安装 systemd 服务并创建账号

```bash
sudo cp deploy/my-server.service /etc/systemd/system/my-server.service
sudo systemctl daemon-reload

# 可选：使用环境变量提供数据库密钥（推荐使用密钥文件时跳过本步）
sudo install -m 600 -o root -g my-server deploy/my-server.env.example /etc/my-server/my-server.env
# 然后编辑 /etc/my-server/my-server.env 中的 MY_SERVER_DB_KEY

# 创建第一个账号（交互输入密码，至少 8 位）；所有应用共用该账号
sudo -u my-server MY_SERVER_CONFIG=/etc/my-server/config.toml \
  /opt/my-server/my-server user create alice --timezone Asia/Shanghai

sudo systemctl enable --now my-server
sudo systemctl status my-server --no-pager

# 健康检查
curl -s http://127.0.0.1:8080/healthz
```

密钥说明：不设置 `MY_SERVER_DB_KEY` 时，首次启动会自动生成 `/var/lib/my-server/db.key`（0600）。也可以改用 `EnvironmentFile=/etc/my-server/my-server.env` 注入 `MY_SERVER_DB_KEY`（文件权限 600）。

---

## 2. 安装并配置 Tailscale

### 2.1 在服务器上安装并加入 tailnet

```bash
curl -fsSL https://tailscale.com/install.sh | sh
sudo tailscale up --hostname=my-server
```

命令会输出一个登录链接，在浏览器中打开并用你的 Tailscale 账号授权。完成后查看状态：

```bash
tailscale status
tailscale ip -4      # 例如 100.101.102.103
```

在 Tailscale 管理后台（<https://login.tailscale.com/admin/dns>）确认：

1. **MagicDNS** 已开启；
2. **HTTPS Certificates** 已开启（Tailscale Serve 自动申请 `*.ts.net` 证书需要）。

### 2.2 用 Tailscale Serve 暴露 HTTPS 入口（推荐）

```bash
sudo tailscale serve --bg 8080
tailscale serve status
```

`tailscale serve status` 会打印类似：

```
https://my-server.tailxxxx.ts.net (tailnet only)
|-- / proxy http://127.0.0.1:8080
```

说明：

- 不要修改应用配置里的 `bind`，保持 `127.0.0.1:8080`；Tailscale Serve 在 `tailscale0` 接口上监听 443 并反代到本机。
- Tailscale Serve 会保留原始 `Host` 头，因此应用的 `Origin` 校验（`Origin: https://my-server.tailxxxx.ts.net` 对比 `Host`）可直接通过。
- 证书由 Tailscale 自动申请/续期，无需自己配置 Caddy/Nginx，也无需开放 443 到公网。
- 如果使用了 UFW/防火墙，确保允许 `tailscale0`：

```bash
sudo ufw allow in on tailscale0
sudo ufw allow 22/tcp
# 不要对公网开放 8080
```

### 2.3 手机/电脑访问

1. 在手机/电脑安装 Tailscale 客户端，登录同一个 Tailscale 账号并开启连接；
2. 打开 `https://my-server.tailxxxx.ts.net` 进入应用中心，点击「撑住」进入 `/pushup/`；
3. 用 `user create` 创建的账号登录一次（会话 Cookie 30 天，所有应用共用）；
4. 之后无论在局域网还是外网，直接打开该地址即可使用。

不需要路由器端口映射，也不需要公网 IP。服务器位于 NAT 后也能用。

### 2.4 只想局域网内使用（不装 Tailscale 客户端）

如果只是家里/办公室局域网访问，可以让应用直接监听局域网地址，或继续监听 `127.0.0.1` 再用 Tailscale Serve 的局域网访问方式；最直接是局域网内设备也装 Tailscale，或临时把 `bind` 改为 `192.168.1.175:8080`（此时是 HTTP，需将 `cookie_secure = false`，不建议在不可信网络使用）。

---

## 3. 公网访问（无 Tailscale 客户端的设备）

如果确实需要任何人/未安装 Tailscale 的设备访问，可使用 **Tailscale Funnel**：

```bash
# 需先在管理后台 ACL 中允许 funnel；启用后公网可访问
sudo tailscale funnel --bg 8080
tailscale funnel status
```

此时必须：

- 保持账号密码登录（绝对不要关闭认证）；
- 使用强密码；
- 关注登录限速（默认 5 次/5 分钟）；
- 定期执行 `my-server db backup` 并异地保存；
- 不想公开时执行 `sudo tailscale funnel --bg off`（或 `tailscale funnel reset`）关闭。

一般个人应用中心只需 **Tailscale Serve**，无需 Funnel。

---

## 4. 备份、升级与运维

### 4.1 定时加密备份

```bash
# /etc/cron.d/my-server-backup（示例，备份密钥与数据库分开保存）
0 3 * * * my-server MY_SERVER_CONFIG=/etc/my-server/config.toml MY_SERVER_BACKUP_KEY='你的独立备份口令' /opt/my-server/my-server db backup /var/lib/my-server/backups/my-server-$(date +\%F).db
```

### 4.2 升级

```bash
# 本地/服务器重新构建后
sudo systemctl stop my-server
sudo install -m 755 target/release/my-server /opt/my-server/my-server
sudo rm -rf /opt/my-server/web && sudo cp -r web /opt/my-server/web
sudo systemctl start my-server
```

启动时会自动执行 refinery 迁移；检测到待应用迁移时会先在 `backup_dir` 生成加密备份。

### 4.3 修改密码 / 新增用户

```bash
sudo -u my-server MY_SERVER_CONFIG=/etc/my-server/config.toml /opt/my-server/my-server user passwd alice
sudo -u my-server MY_SERVER_CONFIG=/etc/my-server/config.toml /opt/my-server/my-server user create bob
```

### 4.4 常见问题

| 现象 | 排查 |
| --- | --- |
| 手机打不开 `*.ts.net` | 确认手机 Tailscale 已连接、MagicDNS 开启；在服务器执行 `tailscale serve status` |
| 登录成功但之后写操作 403 | 检查反向代理是否改写 `Host` 头；Tailscale Serve 默认保留，若改用 Nginx 需加 `proxy_set_header Host $host;` |
| HTTPS 证书申请失败 | 管理后台确认 HTTPS Certificates 已启用；`sudo tailscale cert my-server.tailxxxx.ts.net` 测试 |
| 服务起不来 | `journalctl -u my-server -n 100`；检查 `/var/lib/my-server` 权限属主 `my-server`、`db.key` 为 600 |
| 忘记密码 | `sudo -u my-server ... user passwd alice`（会吊销所有会话） |
| 应用中心能开但打不开 `/pushup/` | 确认 `web/`（含 `index.html`、`shared/`、`pushup/`）完整复制到 `/opt/my-server/web` |
