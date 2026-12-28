# Starling / Sunrise 独立原生模组仓库

本仓库用于集中管理与分发 `dafeiyu-ya` 开发的独立 **Starling（Android）** 与 **Sunrise（Rust Minecraft 26.3）** 原生 `.smod` 模组。  
所有模组均基于公开的 `sunrise-mod-api` 开发、**按独立目录隔离存放**，与游戏本体完全解耦，可直接分享给：

- **[dafeiyu-ya/starling](https://github.com/dafeiyu-ya/starling)**（Starling 简体中文版，配合 [dafeiyu-ya/starling-mod-builds](https://github.com/dafeiyu-ya/starling-mod-builds) 一键云端预编译）
- **官方原版 Starling**（启动器导入 `.smod` 后走云端编译服务）
- **桌面端 Sunrise**（使用 `cargo sunrise-mod build` 或启动器编译）

---

## 模组清单

> 每个模组独立存放在 `mods/<模组ID>/` 文件夹下，互不干扰。

| 模组名称 | 目录 | 模组 ID | 最新版本 | 运行端 | 核心简介 |
| --- | --- | --- | --- | --- | --- |
| **[粒子拼图投影仪](mods/particle_puzzle/README.md)** | [`mods/particle_puzzle/`](mods/particle_puzzle/) | `particle_puzzle` | `0.8.1` | 双端原生 | 3D 星盘投影仪方块 + 手持「星辰指挥棒」（强制绑定校验/潜行右键远程设参/中文悬浮说明/ActionBar轻提示）：深立体 0.9 格斜切水晶环幕画卷与 0.55 格厚 3D 拼图块、全过程时间静止定格（可穿行于凝固的 3D 拼图与烟花间拍照）、快捷节日字幕模板、节奏档位、全异步零卡顿、流式 OGG 循环与光影防过曝 |
| **[星光画师 · 3D 空中绘光笔](mods/sky_painter/README.md)** | [`mods/sky_painter/`](mods/sky_painter/) | `sky_painter` | `0.1.0` | 双端原生 | 手持「星光画笔」按住右键即可在 3D 夜空自由绘光（VR 式笔刷平滑）：4 种 GLSL 程序化光效笔刷（流光丝带/星尘光珠/四角星芒/极光星河）、8 色+七彩流光、左右镜像与六芒星阵对称、笔迹顺序动态重播、星尘消散清空、3D 作品 JSON 蓝图保存与读取、多人联机实时同步与光影防过曝 |

---

## 目录结构约定

```text
starling-mods/
├── AGENTS.md                  # AI 协作手册（三仓库分工、云端编译与实战避坑指南）
├── README.md                  # 仓库总览与模组清单
├── scripts/
│   └── pack_smod.py           # 自动校验并批量打包 mods/ 下所有模组为 .smod
├── .github/workflows/
│   └── pack-mods.yml          # push 自动打包产物，打 v* 标签自动发布 Release
└── mods/
    ├── particle_puzzle/       # 模组 1：粒子拼图投影仪
    │   ├── README.md          # 该模组的详细玩法与说明
    │   ├── sunrise-mod.toml   # 模组元数据（id / version / [native]）
    │   ├── Cargo.toml         # Rust 依赖配置
    │   ├── src/               # Rust 源码
    │   ├── assets/            # 贴图、模型、GLSL 着色器、语言文件
    │   └── data/              # 合成配方、掉落表、方块标签
    ├── sky_painter/           # 模组 2：星光画师 · 3D 空中绘光笔
    │   ├── README.md          # 玩法、画笔与蓝图说明
    │   ├── sunrise-mod.toml   # 模组元数据
    │   ├── Cargo.toml         # Rust 依赖配置
    │   ├── src/               # 3D 曲线/对称引擎、GLSL 渲染器与中文调色板 UI
    │   ├── assets/            # 16×16 像素画笔贴图、程序化光效着色器、语言文件
    │   └── data/              # 自定义物品、独立创造标签页与合成配方
    └── <future_mod_id>/       # 后续新开发的模组直接新建同名目录即可
```

---

## 安装与分享方式

1. 前往本仓库 **[Releases](https://github.com/dafeiyu-ya/starling-mods/releases)** 或最新 **[Actions](https://github.com/dafeiyu-ya/starling-mods/actions)** 下载对应的 `.smod` 文件（例如 `particle_puzzle-0.5.2.smod`）。
2. 打开 **Starling 启动器 → 模组管理 → `+ 导入`**，选择下载好的 `.smod` 文件。
3. 点击该模组旁的 **「编译」**（已云端预编译的版本几秒即可拉取完成），开启模组并启动游戏即可体验。

---

## 本地打包与新增模组指南

### 1. 打包所有或指定模组（需 Python 3.11+）

```sh
# 打包 mods/ 下的全部模组到 dist/
python3 scripts/pack_smod.py --out dist

# 仅打包某一个指定模组
python3 scripts/pack_smod.py --out dist particle_puzzle
```

### 2. 添加新模组步骤

1. 在 `mods/` 下新建独立文件夹 `mods/<你的模组ID>/`（包含 `sunrise-mod.toml`、`Cargo.toml`、`README.md`、`src/`、`assets/`、`data/`）。
2. `sunrise-mod.toml` 需声明 `id`、`version` 以及 `[native]` 下的 `game = "26.3"` 与目标客户端 `sunrise` 构建号（不要设置 `builtin = true`）。
3. 在本文件上方 **「模组清单」** 表格中追加一行新模组条目。
4. 提交并推送至 `main` 分支（自动触发校验与打包）；需要对外发布时推送标签（如 `git tag v0.6.0 && git push origin v0.6.0`）即可自动创建 GitHub Release 并附带全部 `.smod` 安装包。
