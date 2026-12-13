# LayPaw

轻量、高还原的 Windows 活体 2.5D 桌面宠物。当前阶段专心打通 **「用户宠物照片 → 高保真 AI 动作生成与抠图 → 像真活在桌面的 Windows 透明桌宠」** 第一步主线；早期静态 3D 模型、旧版测试样例与历史云端缓存已按用户要求彻底清理。

[自主活动机制](docs/ALIVE.md) · [原生源码](apps/laypaw_win/) · [首版规划](docs/V1.md) · [交接进度](docs/HANDOFF.md)

## 当前仓库结构

| 路径 | 用途 |
| --- | --- |
| [apps/laypaw_win/](apps/laypaw_win/) | Windows 原生 Win32 分层窗口桌宠引擎（Rust，低常驻内存与自主活动状态机） |
| [tools/pet_pipeline/](tools/pet_pipeline/) | 图片预处理、发丝抠图、自动绑定与宠物资产包构建工具 |
| [tools/colab_pet/](tools/colab_pet/) | 可选 Colab 抠图/推理封装脚本与计费对账 |
| [tools/verify.py](tools/verify.py) | 仓库校验入口（Python 语法、流水线测试与 Rust 锁定单元测试） |
| [docs/](docs/) | 规划、自主活动说明与交接记录 |
| `build/` | 运行时临时生成物与本机待测素材（不纳入交付源码） |

## 校验命令

```powershell
python -B -X utf8 tools/verify.py
```

原生 Rust 引擎单独测试：

```powershell
cargo test --locked --manifest-path apps/laypaw_win/Cargo.toml
```
