# Web Terminal v2

基于 Rust + React 的 Web SSH 终端。支持多标签 SSH 会话、SFTP 文件管理、主机监控和命令片段，凭据用 AES-256-GCM 加密后存进 SQLite，前端资源打包进单个可执行文件。

## 功能

- 多标签 SSH 终端：多个独立会话可同时打开。会话常驻服务端，刷新页面或重新登录后会恢复标签、重连并回放历史输出，关闭标签或空闲超时才销毁。支持终端尺寸自适应、断线重连和字号调整。
- SSH 认证：支持密码和 OpenSSH/PEM 私钥（可带口令）。凭据写入 SQLite（`data/web_terminal.db`）前经 AES-256-GCM 加密，不会下发给前端；旧版 `hosts.json` 会自动迁移。
- SFTP 文件管理：侧滑面板可浏览目录、跳转路径、下载、新建目录、重命名和删除；上传支持多选、拖拽、文件夹和并发队列（进度、速度、取消、重试、同名冲突处理）。后端分块流式写入，抽屉宽度可以拖动调整。
- 在线编辑：在 SFTP 中打开文件后，用 CodeMirror 6 编辑，支持常见语言语法高亮、搜索替换、UTF-8/GBK 编码识别、原子写入和远端修改冲突提示。
- 主机监控：右侧抽屉展示 CPU（总/分核/负载）、内存、网络速率、磁盘用量折线图和进程列表（可排序、搜索、发送 TERM/KILL 信号），宽度可以拖动调整。
- 主题：5 套内置主题（Mono Contrast、Desert Rose、Ocean Depths、Modern Minimalist、Arctic Frost），默认 Mono Contrast，界面与终端配色一起切换并保存。
- 命令片段与主机分组：主机按分组折叠，可按标签或关键字搜索；内置常用运维片段，可一键执行或粘贴到当前终端。片段抽屉宽度可以拖动调整。
- 安全：管理员密码以 PBKDF2-HMAC-SHA256 哈希存储，首次访问时由用户自己注册；登录后轮换 Session ID，使用 HttpOnly Cookie 和 `X-CSRFToken` 校验，带安全响应头与防命令注入校验。
- 单二进制部署：前端由 Vite 构建后通过 `rust-embed` 嵌入 Rust 二进制，支持用 `rustls` 直接监听 HTTPS。

## 技术栈

- 后端：Rust、Axum 0.8、Tokio、`russh`（SSH2）、`russh-sftp`（SFTP）、`rusqlite`（SQLite bundled）、`aes-gcm`、`rust-embed`、`axum-server`（`rustls`）
- 前端：React 19、TypeScript、Vite、Tailwind CSS v4、`@xterm/xterm`、`lucide-react`

## 快速开始

### 本地构建

```bash
# 构建前端（输出到 frontend/dist，随后嵌入 Rust 二进制）
cd frontend && bun install && bun run build && cd ..

# 编译并启动服务
cargo run --release
```

### Docker

```bash
docker compose up -d --build
```

### 访问

浏览器打开 `http://localhost:8000`。

首次访问且数据库里没有登录凭据时，页面会显示注册表单。设置管理员用户名和密码（密码至少 6 位）后自动登录。凭据以 PBKDF2-HMAC-SHA256 哈希保存在 SQLite 的 `settings` 表里，不再有内置默认账号或密码。

### 忘记密码

在运行中的容器内执行：

```bash
docker exec web-terminal /app/web-terminal reset-password
```

它只删除 `settings` 表中的 `auth_username` 和 `auth_password_hash`，`/app/data` 里的主机、命令片段、设置都会保留。执行后刷新页面重新注册即可。

## 环境变量

| 变量名 | 默认值 | 说明 |
| --- | --- | --- |
| `BIND_HOST` | `0.0.0.0` | 监听地址 |
| `PORT` | `8000` | 监听端口 |
| `DB_PATH` | `data/web_terminal.db` | SQLite 数据库文件路径 |
| `MASTER_KEY` | *(空)* | AES-256-GCM 主密钥（支持 64 位 hex 或任意口令；未设置时自动持久化到 `MASTER_KEY_FILE`） |
| `MASTER_KEY_FILE` | `data/.master.key` | 自动生成主密钥的存储路径 |
| `SESSION_TTL_SECS` | `28800` | 会话有效期（秒，默认 8 小时） |
| `USE_HTTPS` | `false` | 是否启用 HTTPS |
| `SSL_CERT_PATH` | `certs/cert.pem` | TLS 证书路径 |
| `SSL_KEY_PATH` | `certs/key.pem` | TLS 私钥路径 |
| `LOCAL_SSH_HOST` | `127.0.0.1` | 首次启动自动创建的「本机」主机地址 |
| `LOCAL_SSH_PORT` | `22` | 「本机」主机 SSH 端口 |
| `LOCAL_SSH_USER` | `root` | 「本机」主机用户名 |
| `LOCAL_SSH_PASSWORD` | `default_password` | 「本机」主机密码（与容器内置 sshd 一致） |
| `TERMINAL_SESSION_TTL_SECS` | `86400` | 终端会话空闲保留时长（秒，无浏览器连接时） |
| `TERMINAL_MAX_SESSIONS` | `24` | 同时保留的终端会话上限 |

## 测试

```bash
cargo test
```

## 许可证

MIT License
