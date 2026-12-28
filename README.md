# Starling / Sunrise 独立原生模组仓库

本仓库专门存放由 `dafeiyu-ya` 开发的独立 **Starling（Android）** 与 **Sunrise（Rust Minecraft 26.3）** 原生 `.smod` 模组源码与打包分发。所有模组均基于公开的 `sunrise-mod-api` 开发，**与游戏本体完全解耦**，可自由分享给：

- **[dafeiyu-ya/starling](https://github.com/dafeiyu-ya/starling)**（Starling 中文汉化版，配合 [dafeiyu-ya/starling-mod-builds](https://github.com/dafeiyu-ya/starling-mod-builds) 一键云端编译）
- **官方原版 Starling**（导入 `.smod` 后走官方云端编译服务）
- **桌面端 Sunrise**（使用 `cargo sunrise-mod build` 或启动器一键编译）

---

## 模组列表

| 模组 | ID | 类型 | 简介 |
| --- | --- | --- | --- |
| **[粒子拼图投影仪](mods/particle_puzzle/README.md)** | `particle_puzzle` | 原生模组（双端） | 新增「粒子拼图投影仪」方块：右键可视化配置任意图片、网格与夜空参数，支持方块按钮与红石触发三段式夜空发光粒子拼图演出（含烟花与孔明灯） |

---

## 安装与分享方式

1. 前往本仓库 **[Releases](https://github.com/dafeiyu-ya/starling-mods/releases)** 或最新 **[Actions](https://github.com/dafeiyu-ya/starling-mods/actions)** 页面下载对应的 `.smod` 文件（如 `particle_puzzle-0.1.0.smod`）。
2. 在手机文件管理器中选择用 **Starling** 打开该 `.smod` 文件导入（或放入 `Starling/sunrise-mods/`）。
3. 进入游戏 **选项 → 模组**，开启该模组并点击 **「编译（Compile）」**，等待云端编译完成后重启游戏即可游玩！

---

## 本地打包 `.smod`

仓库自带零依赖校验与打包脚本（需 Python 3.11+）：

```sh
python3 scripts/pack_smod.py --out dist
```

打包产物将输出到 `dist/<mod_id>-<version>.smod`。推送代码到 `main` 分支会自动生成 Artifact，推送 `v*` 标签会自动发布 GitHub Release。
