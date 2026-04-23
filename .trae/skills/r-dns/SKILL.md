---
name: "r-dns"
description: "本地服务域名管理工具，将localhost端口映射到易记的HTTPS域名。当用户需要创建/修改/管理r-dns CLI项目时调用。"
---

# r-dns - 本地服务域名管理器

## 项目概述

r-dns 是一个 Rust CLI 工具，用于管理本地开发服务的自定义域名。它允许开发者使用易记的 HTTPS 域名（如 `https://frontend.cli`）代替 `http://localhost:5173`。

### 核心功能

1. **域名映射**: 将 `*.cli` 自定义域名映射到本地端口
   - `frontend.cli` → `localhost:5173` (前端)
   - `api.cli` → `localhost:8000` (后端)
   - `db.cli` → `localhost:3000` (数据库管理)

2. **HTTPS 支持**: 自动生成自签名证书并让系统信任（绿锁）

3. **反向代理**: 处理 HTTP 和 WebSocket 转发

4. **Hosts 管理**: 自动修改系统 hosts 文件

## 技术选型

### 核心依赖

| 功能 | Crate | 说明 |
|------|-------|------|
| CLI 解析 | `clap` | 简洁的命令行参数，尽量使用位置参数而非 `--` 形式 |
| 反向代理 | `axum` + `hyper` | 高性能 HTTP 代理 |
| WebSocket | `axum` + `tokio-tungstenite` | WebSocket 升级和代理 |
| TLS/SSL | `rcgen` + `rustls` | 自签名证书生成 |
| Hosts 管理 | `hosts-file` | 跨平台 hosts 文件操作 |
| JSON 输出 | `serde` + `serde_json` | 统一的 JSON 格式输出 |
| 日志 | `tracing` | 结构化日志 |

## 命令设计

### 设计原则

- 尽量使用子命令（位置参数）而非 `--` 选项
- 所有输出均为 JSON 格式
- 命令简洁直观

### 命令列表

```
r-dns add <name> <port>          # 添加映射：r-dns add frontend 5173
r-dns remove <name>               # 移除映射：r-dns remove frontend
r-dns list                         # 列出所有映射
r-dns start                        # 启动代理服务
r-dns stop                         # 停止代理服务
r-dns status                       # 查看服务状态
r-dns trust                        # 安装并信任证书
r-dns untrust                      # 移除证书信任
```

### 完整示例

```bash
# 添加前端服务映射
r-dns add frontend 5173
# 输出: {"success":true,"domain":"frontend.cli","port":5173}

# 查看所有映射
r-dns list
# 输出: 
# {
#   "success":true,
#   "mappings":[
#     {"domain":"frontend.cli","port":5173,"status":"running"},
#     {"domain":"api.cli","port":8000,"status":"running"}
#   ]
# }

# 启动代理服务
r-dns start
# 输出: {"success":true,"status":"running","pid":12345}
```

## 项目结构

```
r-dns/
├── Cargo.toml
├── src/
│   ├── main.rs              # 入口点和 CLI 解析
│   ├── cli.rs               # CLI 命令定义
│   ├── config.rs            # 配置管理
│   ├── proxy/
│   │   ├── mod.rs
│   │   ├── server.rs        # 代理服务器
│   │   ├── http.rs          # HTTP 代理
│   │   └── websocket.rs     # WebSocket 代理
│   ├── tls/
│   │   ├── mod.rs
│   │   ├── cert.rs          # 证书生成
│   │   └── trust.rs         # 证书信任管理
│   ├── hosts/
│   │   ├── mod.rs
│   │   └── manager.rs       # hosts 文件管理
│   ├── daemon/
│   │   ├── mod.rs
│   │   ├── server.rs        # 守护进程服务
│   │   └── client.rs        # 客户端控制
│   └── output.rs            # JSON 输出格式
└── tests/
    └── integration.rs
```

## 核心模块说明

### 1. CLI 模块 (`src/cli.rs`)

使用 `clap` 的 derive 模式，定义简洁的子命令：

```rust
#[derive(Parser)]
pub enum Command {
    /// Add { name: String, port: u16 },
    Remove { name: String },
    List,
    Start,
    Stop,
    Status,
    Trust,
    Untrust,
}
```

### 2. 配置模块 (`src/config.rs`)

存储映射关系，保存到 `~/.r-dns/config.json`：

```rust
pub struct Mapping {
    pub domain: String,
    pub port: u16,
    pub created_at: DateTime<Utc>,
}

pub struct Config {
    pub mappings: HashMap<String, Mapping>,
}
```

### 3. 代理模块 (`src/proxy/`)

- **HTTP 代理**: 使用 `axum` 作为反向代理服务器
- **WebSocket 代理**: 处理 `Upgrade` 请求，转发 WebSocket 连接
- **TLS 终止**: 在 443 端口监听 HTTPS 请求

### 4. TLS 模块 (`src/tls/`)

- **证书生成**: 使用 `rcgen` 生成 CA 证书和服务器证书
  - 根 CA: `~/.r-dns/ca.crt`, `~/.r-dns/ca.key`
  - 服务器证书: 通配符 `*.cli`
- **信任管理**:
  - Windows: 将 CA 导入系统证书存储
  - macOS: 使用 `security` 工具
  - Linux: 更新系统 CA 信任

### 5. Hosts 模块 (`src/hosts/`)

- 自动添加/移除 hosts 条目
- 将 `*.cli` 指向 `127.0.0.1` 和 `::1`
- 需要管理员/root 权限

### 6. 守护进程模块 (`src/daemon/`)

- 后台运行代理服务
- 监听 80 和 443 端口
- 通过 Unix Socket 进行进程间通信

## JSON 输出格式

### 成功响应

```json
{
  "success": true,
  "data": { ... }
}
```

### 错误响应

```json
{
  "success": false,
  "error": "错误消息",
  "code": "ERROR_CODE"
}
```

## 实现步骤

### Phase 1: 基础框架
1. 初始化 Cargo 项目
2. 配置依赖
3. CLI 框架搭建
4. JSON 输出模块

### Phase 2: 配置和 Hosts 管理
1. 配置文件读写
2. hosts 文件管理
3. add/remove/list 命令

### Phase 3: TLS 证书
1. CA 证书生成
2. 服务器证书生成
3. 系统信任安装

### Phase 4: 代理服务器
1. HTTP 反向代理
2. WebSocket 代理
3. TLS 终止

### Phase 5: 守护进程
1. 后台服务
2. start/stop/status 命令
3. 进程间通信

## 注意事项

1. **权限**: 修改 hosts 文件和监听 80/443 端口需要管理员权限
2. **跨平台**: 证书信任在不同系统上实现不同
3. **浏览器缓存**: 浏览器可能缓存 HSTS 设置
4. **WebSocket**: 需要正确处理 `Upgrade` 和 `Connection` 头
5. **后台运行**: Windows 服务 / macOS launchd / Linux systemd
