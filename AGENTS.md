# Starling 模组开发 AI 协作手册 (`AGENTS.md`)

本手册面向后续接手开发 **Starling（Android） / Sunrise（Rust Minecraft 26.3）** 独立原生 `.smod` 模组的 AI Agent。通读本文即可在 1 分钟内掌握三仓库分工、云端编译链路、新增模组规范以及已验证的实战避坑清单。

---

## 1. 三仓库生态架构与各自职责

整个体系部署在 GitHub 账号 **`dafeiyu-ya`** 下，采用「客户端本体 / 云端编译服务 / 独立模组源码」三权解耦架构：

| 仓库 | GitHub 地址 | 本地工作目录 | 分支 | 核心职责 |
| --- | --- | --- | --- | --- |
| **客户端本体** | `https://github.com/dafeiyu-ya/starling` | `/data/data/ai.geminia/files/home/workspace/starling` | `starling` | 简体中文汉化版 Starling 客户端源码、APK 自动构建（GitHub Actions），同时是 **`sunrise-mod-api` / 渲染引擎 / 安卓桥接的权威参考源码**。`STORE_REPO` 指向 `dafeiyu-ya/starling-mod-builds`，`packaging/android/build-server.txt` 指向自建 Worker。 |
| **云端编译后端** | `https://github.com/dafeiyu-ya/starling-mod-builds` | `/data/data/ai.geminia/files/home/workspace/starling-mod-builds` | `main` | 自建 Compile v2 原生模组编译与二进制索引仓库。包含 `store-base.yml`（构建客户端 SDK 底座缓存）、`mod.yml`（离线沙箱编译 `.smod` 为 `arm64-v8a` `.so` 并写入 `index.json`）及配套 Cloudflare Worker（`https://starling-compile.dafeiyu-ya.workers.dev`）。 |
| **独立模组仓库（本仓）** | `https://github.com/dafeiyu-ya/starling-mods` | `/data/data/ai.geminia/files/home/workspace/starling-mods` | `main` | 存放所有独立开发的 `.smod` 模组源码、文档、校验打包脚本（`scripts/pack_smod.py`）与自动发布工作流（`.github/workflows/pack-mods.yml`）。**开发新模组只改本仓，无需重新编译 APK！** |

### 协作链路一览

```text
[本仓 starling-mods/mods/<mod_id>/]
        │  1. python3 scripts/pack_smod.py --out /sdcard/gemini
        ▼
  <mod_id>-<ver>.smod
        │  2. POST 到 Cloudflare Worker (/v2/mod?build=<SHA>&abi=arm64-v8a)
        ▼
[starling-mod-builds (mod.yml 离线沙箱编译)]
        │  3. 生成 lib<mod_id>.so 并更新 releases/mods-<SHA>/index.json
        ▼
[手机端 Starling 启动器 (+ 导入 .smod → 点「编译」秒下预编译 .so)]
```

---

## 2. 当前基线与关键常量

> 开发或更新模组前，先核对客户端最新提交号；**若客户端本体未更新，保持下面基线即可直接复用云端预编译缓存**。

- **当前客户端构建号 (`sunrise`)**：`45e8e0192dda58af0e0d7d4c2ea970db439089dc`（`dafeiyu-ya/starling` 的 `starling` 分支 HEAD）
- **目标游戏版本 (`game`)**：`26.3`
- **目标架构 (`abi`)**：`arm64-v8a`
- **自建云端编译接口**：
  `POST https://starling-compile.dafeiyu-ya.workers.dev/v2/mod?build=45e8e0192dda58af0e0d7d4c2ea970db439089dc&abi=arm64-v8a`
- **编译结果核验索引**：
  `https://github.com/dafeiyu-ya/starling-mod-builds/releases/download/mods-45e8e0192dda58af0e0d7d4c2ea970db439089dc/index.json`
- **用户手机交付目录**：`/sdcard/gemini/`（仅存放最终交付给用户的 `.smod` / APK / 文档，不要在此目录跑构建或建软链）
- **手机游戏自定义素材目录参考**（如 `particle_puzzle`）：`/sdcard/Starling/puzzles/` 与 `/sdcard/Starling/puzzles/music/`

> **何时需要更新基线？**  
> 只有当 `dafeiyu-ya/starling` 拉取上游更新并重新编译发布新版 APK 时，才需要：
> 1. 在 `dafeiyu-ya/starling-mod-builds` 触发一次 `store-base.yml` 为新 commit 构建底座；
> 2. 将本仓各模组 `sunrise-mod.toml` 中的 `sunrise = "<新SHA>"` 同步更新并重新提交云端编译。

---

## 3. 本仓目录规范与新增模组清单

```text
starling-mods/
├── AGENTS.md                  # 本文件（AI 协作手册）
├── README.md                  # 仓库总览与【模组清单】表格（新增模组必须同步更新！）
├── scripts/pack_smod.py       # 校验 JSON/TOML 并打包 mods/<id>/ 为 <id>-<ver>.smod
├── .github/workflows/
│   └── pack-mods.yml          # push 自动打包；推 v* 标签自动创建 GitHub Release
└── mods/
    ├── particle_puzzle/       # 参考样板模组（3D 粒子拼图投影仪）
    └── <new_mod_id>/          # 新模组独占目录（名称与 sunrise-mod.toml 的 id 一致）
        ├── README.md          # 该模组的独立玩法与使用说明
        ├── sunrise-mod.toml   # 模组清单（见下方规范）
        ├── Cargo.toml         # Rust crate 配置（crate-type = ["cdylib"]）
        ├── src/lib.rs         # 入口（#[mod_api::sunrise_mod] impl Hooks）
        ├── assets/<mod_id>/   # 贴图、模型、GLSL 核心着色器、lang/zh_cn.json & en_us.json
        └── data/<mod_id>/     # 方块/物品声明、配方、掉落表、creative_tab/*.json
```

### `sunrise-mod.toml` 必填规范

```toml
id = "my_mod"
name = "我的模组 (My Mod)"
version = "0.1.0"
description = "简明中文介绍"
authors = ["dafeiyu-ya"]
license = "PolyForm Shield 1.0.0"
side = "both" # "both" | "client" | "server"

[native]
game = "26.3"
sunrise = "45e8e0192dda58af0e0d7d4c2ea970db439089dc"
```

- **绝对禁止**写 `builtin = true`（独立 `.smod` 校验会直接拒绝）。
- `[native]` 下必须同时具备 `game` 和 `sunrise`，否则 Starling 启动器导入时会报缺失字段。

### `Cargo.toml` 与离线沙箱依赖铁律

云端 `mod.yml` 在**无外网离线沙箱**中编译 `.smod`，只能复用 `dafeiyu-ya/starling` 工作区 `Cargo.lock` 中已有的 crate（不可引入外部新 crate）：

```toml
[lib]
crate-type = ["cdylib"]

[dependencies]
sunrise-mod-api = { path = ".sunrise/sdk/api/crates/sunrise-mod-api" }
```

- `sunrise-mod-api` 在 Rust 代码中的 lib 名称为 **`mod_api`**。
- 已实测在离线沙箱可直接使用的常用依赖：`serde`、`serde_json`、`log`、`image = { version = "0.25", default-features = false, features = ["png", "jpeg", "webp"] }`、`symphonia = { version = "0.5", default-features = false, features = ["ogg", "vorbis"] }`（注意：lockfile 中**没有 mp3 解码器**）。
- 引入其他依赖前，务必先在 `/data/data/ai.geminia/files/home/workspace/starling/Cargo.lock` 确认精确版本号与可用 features。

---

## 4. 标准开发、打包、云端编译与发布流程

每次完成功能开发或修复后，严格按以下 5 步执行：

1. **格式化与打包校验**：
   ```sh
   cd /data/data/ai.geminia/files/home/workspace/starling-mods
   rustfmt --edition 2024 mods/<mod_id>/src/*.rs
   python3 scripts/pack_smod.py --out /sdcard/gemini <mod_id>
   ```
   （升级版本号后记得清理 `/sdcard/gemini/` 中该模组的旧版本 `.smod`。）
2. **更新文档并提交推送**：
   - 更新 `mods/<mod_id>/README.md` 与根目录 `README.md` 的 **模组清单**；
   - `git add -A && git commit -m "..." && git push origin main`（提交信息不加 `Co-Authored-By:`）。
3. **触发自建云端预编译**：
   ```sh
   curl -fsSL -X POST -H "Content-Type: application/octet-stream" \
     --data-binary @/sdcard/gemini/<mod_id>-<ver>.smod \
     "https://starling-compile.dafeiyu-ya.workers.dev/v2/mod?build=45e8e0192dda58af0e0d7d4c2ea970db439089dc&abi=arm64-v8a"
   ```
   返回 `{"job":"<JOB_ID>","repo":"dafeiyu-ya/starling-mod-builds","tag":"..."}`。
4. **必须核验 `index.json` 的 `"state": "done"`（铁律！）**：
   - **切勿只看 GitHub Actions `mod.yml` 绿勾！** 即使 Rust 编译失败，`mod.yml` 仍会以退出码 0 结束并把报错写入 `index.json` 的 `"failed"` 数组。
   - 监听 `mod.yml` 完成后，必须拉取 `index.json?t=$(date +%s)` 检查 `<JOB_ID>` 是否出现在 `"mods"` 中且 `"state": "done"`；若在 `"failed"` 中，直接用 `gh run view <RUN_ID> -R dafeiyu-ya/starling-mod-builds --log` 看完整编译器报错并修复重编，直到 `"state": "done"`！
5. **对外发布 Release（里程碑版本）**：
   - 确认预编译通过后打标签推送（如 `git tag vX.Y.Z && git push origin vX.Y.Z`），`pack-mods.yml` 会自动发布包含 `.smod` 的 GitHub Release。

---

## 5. 实战避坑指南（来自已踩过的真实坑）

### 5.1 绝不猜测 `mod_api` 签名——直接查本地权威源码
本地 `/data/data/ai.geminia/files/home/workspace/starling` 已完整检出与线上 APK 完全一致的源码，开发前直接用 `rg` 核对：
- API 词汇与事件/句柄定义：`crates/sunrise-mod-vocab/src/`
- 官方中文/英文模组开发文档：`docs/modding/src/`（尤其是 `how-to/content-mods.md` 和 `how-to/client/render-pipelines.md`）
- 引擎实际行为核查：`crates/sunrise-client-render/src/`、`crates/sunrise-client-gameplay/src/`

### 5.2 锁顺序与防 ANR 死锁红线
- **全局 `Mutex`（如 `SHARED`）必须是严格叶锁**：绝对不要在持有 `SHARED.lock()` 期间调用任何 `ClientHost` 方法（如 `mod_screen_open`、`mod_screen_close`、`close_screen`、`create_dynamic_texture`、`update_dynamic_texture`、`chat_line`、`play_local_sound`、`open_audio_stream`、`to_server.send`）。
- 原因：`mod_screen_open` 会**同步重入** `screen_init_post`，若外层还锁着 `SHARED` 必死锁导致安卓 ANR 闪退！正确做法：锁内克隆所需数据并立即释放锁，再在锁外调用 `ClientHost`。
- 对 `MutexGuard<'_, State>` 做多字段拆分借用时，先写 `let st = &mut *guard;`，否则会报 `E0499` / `E0502`。

### 5.3 自定义模组界面 (`ModScreen`) 与安卓中文输入法
- **背景绘制时机**：面板背景、预览图、标题文字一律画在 `screen_render_background`（按钮下方），不要画在 `screen_render_post`（会盖暗按钮）。
- **按钮点击刷新界面**：当界面已经打开时，直接调用 `mod_screen_open(MOD_ID)` 是空操作；需设置标记并在 `render_frame_pre` 中执行 `host.mod_screen_close(MOD_ID); host.mod_screen_open(MOD_ID);`。
- **`TextAlign::Centre` 坐标**：`canvas.text_with_word_wrap` 的 `pos[0]` 是文本框**左边界**而非中心 X。
- **安卓中文输入法限制**：Starling 安卓的 `TextMirror.java`（见 `crates/sunrise-client-gameplay/src/game/starling/touch/text_mirror.rs`）目前仅接管原版输入框（聊天栏/告示牌/铁砧），模组 `TextField` 会回退到 `NativeActivity` 导致中文输入法提交的汉字被丢弃。
  - **推荐方案**：界面内用 `host.clipboard_text()` 做 **「📋 粘贴」** 按钮 + 注册客户端聊天栏指令（如 `/puzzle text <文字>`，聊天栏走原版 `TextMirror` 100% 支持所有中文输入法）。

### 5.4 自定义着色器管线与光影包防过曝
- **光影包双重伽马 + 夜间曝光陷阱**：查看 `crates/sunrise-client-render/src/gfx/mod_pipelines/pack.rs` 可知，开启 Iris/Photon/BSL/Complementary 光影包时，模组自定义管线会以 **gamma fragment module** 直接写入光影的线性 `colortex0`（先于 `composite` + `final` 的夜间自动曝光与 `pow(x, 1/2.2)` 伽马编码）。若直接输出 sRGB `0.8..1.0` 会被双重伽马 + 曝光推成严重发白过曝！
- **标准解法**：
  - 在 `submit_custom_geometry` 中用 `host.shader_pack_state().is_some()` 自动检测是否开启光影；
  - 开启光影时切换到带 `SHADER_PACK` 宏的管线，片段着色器先执行 `pow(max(tex.rgb, vec3(0.0)), vec3(2.2))` 线性解码，再乘以 `vertexColor.rgb` 曝光补偿（建议默认 `~0.30`，提供 `0.18 / 0.30 / 0.50` 档位）；无光影时切回原版 1:1 sRGB 管线。
- **细腻粒子渲染**：不要用无纹理 `WorldQuad`（边缘硬、锯齿方块感重）。注册复用 `minecraft:core/position_tex_color` 顶点着色器、无采样器的程序化片段着色器（`PipelineBlend::Additive` 用于星尘/星芒/光束/烟花，`PipelineBlend::Translucent` 用于柔和实心物体，均设 `.depth_write(false).cull(false).optional()`），通过 `UV.y` 区间编码多种形状，一次 `draw_vertices` 合批绘制。GLSL 中所有 `pow(base, exp)` 务必对 `base` 做 `max(base, 0.0001)` 以防移动端 GPU 驱动出 NaN。

### 5.5 创造模式物品栏、音频与联机同步速查
- **让玩家在创造背包直接拿到物品（不必敲 `/give`）**：
  1. 添加 `data/<mod_id>/sunrise/creative_tab/<tab>.json`（同时自动加入创造模式「搜索」栏）并在 `lang/*.json` 补上 `itemGroup.<mod_id>.<tab>`；
  2. 实现 `Hooks::build_creative_mode_tab_contents`，向 `"minecraft:functional_blocks"` / `"minecraft:redstone_blocks"` 等原版分类页插入物品（注意：`ItemStack::new(key, 1)` 返回的是 **`Option<ItemStack>`**，不是 `Result`！）。
- **音频停止**：在 `SoundRef` 自身调用 `sound.fade(host, 0.0, 20)` / `sound.stop(host)`（不是 `host.sound_stop`）。
- **联机双向同步**：定义 `#[derive(Clone, Debug, mod_api::Wire)]` 结构体，在 `register()` 中用 `registrar.payload_handlers().registrar("1").play_bidirectional_typed(...)` 获取 `(ToServer<T>, ToClient<T>)`，服务端收到后用 `to_client.send_to_all(server, &pkt)` 广播给全员，客户端收到后入队并在 `render_frame_pre` 消费。

### 5.6 环境与安全红线
- 手机端安装测试原生 `.smod` 必须通过 Starling 启动器 **`+ 导入`**（放到 `sunrise-native-mods/`），不要手工复制到普通 `sunrise-mods/`（否则看不到「编译」按钮）。
- 绝对不要提交签名密钥、Cloudflare / GitHub Token 或 Mojang 受版权保护的资源文件。
- 需要查看真机崩溃日志时，走 `priv 'dumpsys activity exit-info io.github.juanluci.starling'` 或 `priv 'logcat ...'`（遵循宿主环境提权规范）。
