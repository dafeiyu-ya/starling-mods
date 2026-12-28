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
| **[粒子拼图投影仪](mods/particle_puzzle/README.md)** | [`mods/particle_puzzle/`](mods/particle_puzzle/) | `particle_puzzle` | `0.6.1` | 双端原生 | 3D 星盘投影仪方块 + 手持「星辰指挥棒」远程遥控（创造物品栏直接拿取）：真 3D 前后纵深空间随机 1～3 发烟花错位齐射、拼图块 3D 水晶厚边与 3D 弧线流光拖尾、双层景深夜空孔明灯/礼花、成画 3D 轻柔摇曳、相册丝滑谢幕转场、自定义音乐循环淡入淡出、逐字浮现夜空字幕与光影防过曝 |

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
