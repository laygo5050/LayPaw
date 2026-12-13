# 交接记录 · 2026-12-13

## 当前决定

LayPaw 是轻量的 Windows 桌面软件。用户要先实现四个离线模块，跨电脑串门后续加入。用户曾明确要求清空旧项目，现按交接需求整理新实验。旧原生原型缺少 src/main.rs，未将旧壳和旧版联网优先方案恢复到工程。现有网页用于看模型，不能当成 Windows 安装包。

| 交付项 | 当前状态 | 证据 |
| --- | --- | --- |
| 橘子样图到原始 GLB | 历史 A100 实验跑通单个样本 | [输入](../art/LayPaw-Idle.png)、[原始 GLB](../baseline/Juzi-Pixal3D.glb)、[运行数据](../baseline/Juzi-Pixal3D.json) |
| 本地处理与展示 | 已从新项目重新生成，同机文件一致 | [修复版](../baseline/Juzi-LayPaw.glb)、[独立预览页](../baseline/Juzi-LayPaw.html)、[结构报告](../baseline/final-check.json) |
| 视觉质量 | **未通过** | [目标](../art/target.png)、[放大效果](../baseline/closeup.png)、[灰模](../baseline/clay.png)、[侧面](../baseline/side.png)、[背面](../baseline/back.png) |
| 定制桌宠 | 仅验证示例。无通用照片处理、骨骼或动画 | 以单张风格化猫图生成，未验证真实用户的猫狗 |
| Windows 客户端、水族馆、城市、仓鼠 | 待开发和实机验收 | [首版用例、性能和交付建议](V1.md) |
| 联网串门 | 后续必做 | 首版不做服务端和配对 |

## 已知问题与下一步

主人的目标图里眼睛透亮，脸型圆，毛流柔软，爪趾清楚。当前成品眼白突兀，脸颊虎斑在灰模中出现凹槽，毛发缺少层次，胡须过亮，铃铛、脚趾不够精细。主体共用一套带贴图的 PBR 材质，修复版另有胡须材质，没有独立眼球和绒毛系统。不可见区域由模型推测。4K 贴图和零校验错误不能证明好看。

若本轮任务仍为宠物打样，建议先验证脸部和毛发。保留原图表情和歪头角度，以可定制的基础猫模型测试独立眼球、脸颊轮廓和毛发效果。提交正面等高对比、192 像素视图、侧背视图及灰模，记录光照和硬件消耗。**这条路线仍待验证**，不要默认现模型已获认可。若任务是开发其他模块，可用临时占位素材独立推进。

## 历史实验与本轮复核

- 历史实验使用 TencentARC/Pixal3D，A100 80 GB，种子 42，1536 分辨率，4096 贴图。推理和导出 440.88 秒，峰值预留显存 35.729 GiB。本次系列试验当时累计约 4.72 额度，含前面的尝试，不能当作单次价格。
- 原始 960,809 个三角面，46,867,060 字节。对这只猫修补表面、简化、重做 UV、转移贴图、修补围巾和六根胡须并校正姿态后，剩 189,188 个三角面，8,993,344 字节。原件和处理后文件分别留存。
- 本轮只做本机交接，未开云端。适配相对路径，拆出笔记本实用的 8 个内嵌文件，去掉不匹配的旧 G4 安装流程，将原缓存测试改为 A100 清单和 Python 3.10 路径测试，补充离线验证工具。所有命令见 [复现说明](REPRODUCE.md)。
- 当前机器的 Python 3.14 已通过基础检查和 Pillow 贴图正反例。缓存恢复测试中，Windows 无创建符号链接权限，外部符号链接归档用例跳过。内部链接解包回退为普通文件，没有验证真实符号链接的创建。未修改系统权限。
- 复用本机已有的 Python 3.12 依赖在 CPU 完成全流程重建。Node 24 通过离线锁定依赖构建预览。新生成的模型、HTML 和未执行的笔记本分别与原始归档 SHA-256 一致。两份基准 GLB 和本地重建 GLB 均通过 gltf-validator，零错误和零警告。
- 本轮未重新执行远端推理、PyTorch 注意力对照、Windows 客户端测试及美术复审。模型权重和运行时仍依赖原云盘缓存，不能在空白账号直接运行。交接不代表获得商用或发布许可。

## 后续记录模板

每轮追加日期、执行工具及实际模型、目标、改动文件、测试命令、结果与证据路径、未验证项、已知问题和建议的下一步。重要决策注明是用户确认还是工程建议。避免写入登录凭据、账号标识、完整会话或私密图像。

---

## 2026-12-13 · 本地可验证美术小样实验（基础猫 + 独立眼球 + Shell Fur）

- **实际执行者与决策来源**：Antigravity（用户本轮明确选择推进“可本地验证的美术小样方案”；未调用 Cursor / Codex，未动用云端 GPU，未修改 `art/`、`baseline/`、`viewer/`、`experiments/a100/` 与 `experiments/mesh/`）。
- **本轮目标**：按 [V1.md](V1.md) 与本文件“下一步”建议，验证以程序化可定制基础猫、4 层独立眼球（巩膜/虹膜/高光角膜/眼睑）、3 趾分体爪及 16 层 Instanced Shell Fur + 绒光材质替代“单网格雕刻纹路”方案，并产出等高正面、192 px 桌面实寸、侧背视图与灰模对比证据。
- **新增文件（均在 `experiments/art_proto/` 与 `build/art_proto/`）**：
  - [experiments/art_proto/README.md](../experiments/art_proto/README.md)：实验说明与单行复现命令
  - [experiments/art_proto/presets/juzi.json](../experiments/art_proto/presets/juzi.json)、[milk_cow.json](../experiments/art_proto/presets/milk_cow.json)：橘子与奶牛猫两套可参数化预设（验证同一套基础模型管线可切换花色/比例/虹膜/领巾）
  - [experiments/art_proto/glb_writer.py](../experiments/art_proto/glb_writer.py)：自包含 glTF 2.0 `.glb` 导出器（含严格法线归一化、按材质按需输出 `TEXCOORD_0` 与 `TANGENT`）
  - [experiments/art_proto/textures.py](../experiments/art_proto/textures.py)：1024×1024 无缝球面头部与 2×2 身体图集毛色/微绒法线烘焙、512×512 虹膜与领巾织物贴图
  - [experiments/art_proto/cat_mesh.py](../experiments/art_proto/cat_mesh.py)：光滑无凹槽头身、前向粉嫩内耳、4 层独立眼球（`Eye_Sclera_*`/`Eye_Iris_*`/`Eye_Cornea_*`/`Eye_Eyelid_*`）、分体 3 趾前爪与开槽金铃铛
  - [experiments/art_proto/proto_viewer.mjs](../experiments/art_proto/proto_viewer.mjs)、[build_viewer.mjs](../experiments/art_proto/build_viewer.mjs)：Three.js 离线审查器，支持 `MeshPhysicalMaterial` 透明清漆角膜、16 层 `InstancedMesh` Shell Fur（眼鼻嘴周自动衰减）及黏土/绒毛/192px 切换
  - [experiments/art_proto/capture.mjs](../experiments/art_proto/capture.mjs)、[compose_compare.py](../experiments/art_proto/compose_compare.py)、[test_proto.py](../experiments/art_proto/test_proto.py)：离线 CDP WebGL 截图与基准采集、等高对照板合成及自动化几何/光滑度/`gltf-validator` 单测
- **复现命令与实际实测结果**：
  1. `python -B -X utf8 experiments/art_proto/generate.py --preset experiments/art_proto/presets/juzi.json --out build/art_proto/Juzi-Proto.glb` 及 `milk_cow.json`：成功导出 `Juzi-Proto.glb`（7,456,564 字节，32 网格，14 材质，101,040 三角面，53,399 顶点）与 `MilkCow-Proto.glb`（7,203,192 字节，同拓扑），无 Python 运行时告警。
  2. `node experiments/art_proto/build_viewer.mjs ...`：`Juzi-Proto.glb` 与 `MilkCow-Proto.glb` 均通过 `gltf-validator`（`errors=0, warnings=0`），并生成离线审查页 [Juzi-Proto.html](../build/art_proto/Juzi-Proto.html) 与 [MilkCow-Proto.html](../build/art_proto/MilkCow-Proto.html)。
  3. `node experiments/art_proto/capture.mjs` + `python -B -X utf8 experiments/art_proto/compose_compare.py`：在本机 Chrome D3D11 ANGLE（`NVIDIA GeForce RTX 4070`，`NeutralToneMapping`，曝光 `1.02`，主光 `3.1`，环境 `0.72`，补光 `0.85`，轮廓光 `1.35`，半球光 `0.24`）下完成多视角与 192×192 截图，详情记录于 [metrics.json](../build/art_proto/metrics.json)：
     - 开启 16 层 Shell Fur：`47` draw calls，`1,118,260` 渲染三角面，30 帧平均 `0.427 ms`；
     - 关闭 Shell Fur：`34` draw calls，`101,044` 渲染三角面，30 帧平均 `0.287 ms`。
  4. `python -B -X utf8 experiments/art_proto/test_proto.py`：通过双预设确定性生成、单位法线/UV 合法性、独立眼球组件存在性、脸颊曲率光滑度残差检查（`< 0.008`，无虎斑凹槽）与 `gltf-validator` 零错误零警告。
  5. `python -B -X utf8 tools/verify.py` & `npm.cmd --prefix viewer test`：基线归档全部通过（`test_restore.py` 中 1 项 Windows 符号链接测试因权限跳过，其余 `OK`），`Juzi-Pixal3D.glb`、`Juzi-LayPaw.glb` 与 `build/Juzi-Rebuilt.glb` 均 `0 errors, 0 warnings`。
- **视觉证据路径**：
  - 猫咪等高正面三联对比：[compare_front_equal_height.png](../build/art_proto/compare_front_equal_height.png)
  - 灰模光滑度 / 特写眼神 / 绒毛开关对比：[compare_details_and_clay.png](../build/art_proto/compare_details_and_clay.png)
  - 侧面 / 背面（单图推测区）/ 192px 实寸 / 奶牛猫第二预设：[compare_views_and_presets.png](../build/art_proto/compare_views_and_presets.png)
- **已知问题、未验证项与诚实状态说明**：
  - **视觉质量尚待用户正式验收（不得视为已通过）**：本轮原型显著消除了灰模脸颊凹槽并提升了眼球高光透亮感、三趾爪清晰度与领巾铃铛分离度，但程序化脸型圆润度、毛流蓬松质感与目标手绘插画仍有风格差异，且领巾上缘仍有少量前腿最外层 Shell Fur 毛尖像素轻微触边。
  - **未验证项**：真实用户猫/狗照片到该基础猫参数的自动拟合链路；骨骼绑定与待机/抚摸/叼信封动画；低配核显/集显设备上 Shell Fur 帧耗时；Rust + Win32 原生桌面客户端窗口、像素命中及 10 分钟待机内存/CPU 实测；剪贴板仓鼠、桌面城市与桌面水族馆。
- **建议的下一步**：
  1. 请用户对比 [compare_front_equal_height.png](../build/art_proto/compare_front_equal_height.png) 与 [Juzi-Proto.html](../build/art_proto/Juzi-Proto.html) 确认美术方向（基础猫比例/眼神/绒毛厚度是否认可，或需进一步靠拢 `art/target.png`）。
  2. 若视觉小样方向确认，即可并行推进：**HeadPivot + 眼睑眨眼/眯眼 + 尾/耳骨骼动画**，以及 **Rust + Win32 原生透明常驻小窗与剪贴板/空闲时长底座验证**（按 [V1.md](V1.md) 实测 192 px 待机资源占用）。

---

## 2026-12-13（续）· 切换至 2.5D 活体原画路线并交付原生 Rust + Win32 桌宠原型

- **实际执行者与决策来源**：Antigravity（用户审阅 3D 小样对比图后指出纯代码 3D 模型“像假模型、外观不像、不能动”，明确拍板切换至“路线 A：2.5D 活体动效 + 原生 Rust Windows 桌宠 `.exe`”）。
- **本轮目标**：直接基于高精原图（[LayPaw-Idle.png](../art/LayPaw-Idle.png)、[LayPaw-Pet.png](../art/LayPaw-Pet.png)、[LayPaw-Letter.png](../art/LayPaw-Letter.png)）构建分层 2.5D 资产包，并以零外部依赖 Rust + Win32 编译出可直接在 Windows 桌面透明挂机、按像素点击穿透、拖拽、摸头冒爱心、眼神跟随鼠标与自然眨眼的原生客户端 `LayPaw.exe`。
- **新增文件**：
  - [tools/prepare_pet_pack.py](../tools/prepare_pet_pack.py)：将原图拆分为 512×512 预乘 BGRA `.lpimg` 分层（`idle`、`pet`、`letter`、`idle_sclera`、`eye_iris`、`masks` 含眨眼/眼眶/头部权重/尾巴权重）与 `rig.json`，并输出 [debug_masks.png](../build/laypaw_win/debug_masks.png)。
  - [apps/laypaw_win/Cargo.toml](../apps/laypaw_win/Cargo.toml) 与源码：`src/main.rs`、`src/asset.rs`、`src/config.rs`、`src/physics.rs`、`src/renderer.rs`、`src/win32.rs`。
  - [tools/compose_pet_preview.py](../tools/compose_pet_preview.py)：将 `--export-preview` 输出的动画帧合成为 8 状态拼图与动态 GIF。
  - 可运行便携产物：`build/laypaw_win/LayPaw.exe`（255,488 字节）与 `build/laypaw_win/assets/juzi/`。
- **复现命令与实测结果**：
  1. `python -B -X utf8 tools/prepare_pet_pack.py`：成功生成 `build/laypaw_win/assets/juzi/` 全部 `.lpimg` 与 `rig.json`。
  2. `cargo test --manifest-path apps/laypaw_win/Cargo.toml`：0 警告，7/7 单元测试全部通过（含眨眼归零、视线/挤压边界、摸头与粒子状态机、损坏配置回退、负坐标副屏夹紧、离屏粒子边界防溢出、透明边缘/不透明中心命中校验）。
  3. `cargo build --release --manifest-path apps/laypaw_win/Cargo.toml`：0 警告编译产出 255,488 字节 `LayPaw.exe`。
  4. `build\laypaw_win\LayPaw.exe --benchmark 3`（192×192 纯 CPU 2.5D 渲染）：3,000.8 ms 内渲染 2,189 帧，平均 **`1.371 ms/帧`**，工作集 **`13.02 MB`**，专用提交 **`7.41 MB`**。
  5. `build\laypaw_win\LayPaw.exe --smoke-test`（256×256 真实 Win32 `WS_EX_LAYERED` 透明窗口 + `UpdateLayeredWindow` + `Shell_NotifyIconW` 托盘图标）：`tray_added=true`，单帧 `2.423 ms`，工作集 **`17.14 MB`**，专用提交 **`8.15 MB`**，正常退出后 `Get-Process LayPaw` 无残留进程。
  6. `python -B -X utf8 tools/verify.py`：基线文件全部通过未破坏（1 项 Windows 符号链接测试按环境限制跳过）。
- **视觉证据路径**：
  - 8 状态活体动作对照图：[preview_states.png](../build/laypaw_win/preview_states.png)（待机、右看歪头、左上看、半眨眼、闭眼、摸头眯眼吐舌+爱心、拖拽摇摆、叼信封）
  - 连续动画 GIF：[preview_live.gif](../build/laypaw_win/preview_live.gif)
  - 遮罩与眼白修补检查：[debug_masks.png](../build/laypaw_win/debug_masks.png)
- **已验证边界与未测项**：
  - **已实机验证**：双状态图渲染、Win32 分层窗口创建与销毁、托盘创建与清理、单帧内存与渲染耗时（< 18 MB、1.37–2.42 ms）。
  - **尚待用户桌面对话验收 / 未测项**：用户在真实桌面上的连续拖拽、右键菜单、10 分钟待机平均 CPU（目标 < 0.5%）、多显示器 100%/150%/200% 缩放与锁屏恢复表现；任意用户猫狗照片自动转 2.5D 分层资产包流水线；剪贴板仓鼠、桌面水族馆与桌面城市模块。
- **建议的下一步**：
  1. 请用户直接双击运行 [LayPaw.exe](../build/laypaw_win/LayPaw.exe)（需同目录下的 `assets/juzi/`），在桌面上体验呼吸、眨眼、眼神跟随鼠标、摸头冒爱心、拖拽甩摆、双击叼信封与右下角托盘菜单。
  2. 在确认桌面交互手感后，按 [V1.md](V1.md) 先做 **剪贴板仓鼠小实验**（验证复制/粘贴触发信号边界）并逐项接入桌面水族馆与桌面城市模块，同时规划从真实猫狗照片生成 2.5D 分层资产的流水线。

---

## 2026-12-13（续 2）· 通用图片转 2.5D 自动绑定流水线 & 客户端一键选图热切换

- **实际执行者与决策来源**：Antigravity（用户明确要求“先搞用户上传图片，根据用户图片生成 2.5D 桌面宠物”，并选择“通用自动绑定 + 客户端导入切换 + 测试猫/狗样本全流程验证”）。
- **本轮目标**：摆脱单样本硬编码坐标，建成任意猫/狗通用图片导入到 2.5D 分层包的本地自动管线，为客户端接入原生文件选框导入与多宠物热切换，并在不对称三花猫、单图柯基犬与橘子样本上实测验证。
- **新增与改动文件**：
  - [tools/pet_pipeline/bg_remove.py](../tools/pet_pipeline/bg_remove.py)：透明图清理 + 边缘种子漫水抠图（白底紧阈值保护白色爪垫）+ 统一构图居中落地。
  - [tools/pet_pipeline/auto_rig.py](../tools/pet_pipeline/auto_rig.py)：通用剪影与对称双眼检测（黑瞳+高光双线索，支持左/右/无尾及头颈分界检测，支持 `overrides.json` 手工覆写）。
  - [tools/pet_pipeline/layer_builder.py](../tools/pet_pipeline/layer_builder.py)：通用眼白修补与虹膜剥离、单图缺失时自动提取眼周毛色合成闭眼眯眼 `pet.lpimg` 与信封 `letter.lpimg`、原子暂存切换写入。
  - [tools/pet_pipeline/stylizer.py](../tools/pet_pipeline/stylizer.py)：可插拔风格化接口与标准化提示词（离线直通 + 需用户授权秘钥的云端占位符）。
  - [tools/pet_pipeline/import_pet.py](../tools/pet_pipeline/import_pet.py)、[calibrate_html.py](../tools/pet_pipeline/calibrate_html.py)、[compose_pipeline_compare.py](../tools/pet_pipeline/compose_pipeline_compare.py)、[test_pipeline.py](../tools/pet_pipeline/test_pipeline.py)。
  - [apps/laypaw_win/src/](../apps/laypaw_win/src/)（`asset.rs`/`config.rs`/`physics.rs`/`renderer.rs`/`win32.rs`/`main.rs`）：新增多宠物目录扫描与持久化 `active_pet`、左右/无尾摆动适配、`GetOpenFileNameW` 系统选图、`CreateProcessW` 静默调用 `import_pet.py`、右键“导入我的宠物图片…”与“切换宠物”动态子菜单、以及 `--pet <id>` 参数。
  - 可运行新版客户端：`build/laypaw_win/LayPaw-PhotoImport.exe`（因检测到旧版 `LayPaw.exe` 正在用户桌面运行，未强行覆盖或终止用户当前进程；两版共用 `build/laypaw_win/assets/`）。
- **复现命令与实测结果**：
  1. `python -B -X utf8 tools/pet_pipeline/import_pet.py ...`：
     - `juzi`（3 图，左尾）：自动识别置信度 `0.807`，`tail_side="left"`。
     - `calico_cat`（AI 实拍 `calico_photo.png` 风格化后的不对称三花猫 2 图，右尾）：自动识别置信度 `0.98`，`tail_side="right"`。
     - `corgi_dog`（单张柯基犬白底图）：自动识别置信度 `0.98`，`tail_side="none"`，自动合成闭眼 `pet.lpimg` 与 `letter.lpimg`，白色前爪完整保留。
  2. `python -B -X utf8 tools/pet_pipeline/test_pipeline.py`：全部通过（含 3 宠自动绑定验证、单图合成、以及损坏 PNG / 空文件 / `.txt` 失败回退且绝不破坏既有 `juzi` 包）。
  3. `cargo test --manifest-path apps/laypaw_win/Cargo.toml` & `cargo build --release`：0 警告，7/7 单元测试通过。
  4. `build\laypaw_win\LayPaw-PhotoImport.exe --pet calico_cat --smoke-test` 与 `--pet corgi_dog --smoke-test`：均 `tray_added=true`、单帧 `2.187 ms` / `2.615 ms`、工作集 `17.51 MB`（专用提交 `8.29 MB` / `8.28 MB`），干净退出。
  5. `python -B -X utf8 tools/verify.py`：基线文件全部通过未破坏。
- **视觉证据路径**：
  - 跨物种全流程对照板：[compare_photo_to_live_pet.png](../build/pet_pipeline_test/compare_photo_to_live_pet.png)（含三花实拍→风格化→活体视线/眨眼/摸头爱心、单图柯基自动合成全态、橘子通用自动绑定）
  - 动态 GIF：[calico_live.gif](../build/pet_pipeline_test/calico_live.gif)、[corgi_live.gif](../build/pet_pipeline_test/corgi_live.gif)
  - 离线特征点微调器：[calibrate.html](../build/laypaw_win/calibrate.html)
- **边界与已知限制（诚实说明）**：
  - **复杂实拍背景边界**：在 `calico_photo.png`（木地板 + 米色墙面混合实拍）直接绕过第 ① 步进行简单颜色漫水抠图时，会因白胸毛接近墙色而误抠且受暗色环境块干扰；**日常带复杂生活背景的手机照片，正式版仍需先经过第 ① 步（AI 主体抠图/风格化转白底或透明底立绘）**，再进入第 ② 步通用 2.5D 自动绑定。
  - **云端风格化未接入实时 API**：[stylizer.py](../tools/pet_pipeline/stylizer.py) 当前为离线直通 + 需用户授权的云端接口契约；柯基单图样本因图像生成子代理当日额度耗尽改用程序化标准柯基测试图替代，后续可补真狗实拍转绘验证。
  - **桌面交互待用户实机体验**：Windows 文件框导入与切换菜单已在代码中实装编译，尚待用户在桌面关闭旧版后运行 `LayPaw-PhotoImport.exe` 实机点选测试。
- **建议的下一步**：
  1. 关掉桌面上正在运行的旧版 `LayPaw.exe`，双击 [LayPaw-PhotoImport.exe](../build/laypaw_win/LayPaw-PhotoImport.exe)，右键试一下 **「切换宠物」**（橘子 / 三花猫 / 柯基）和 **「导入我的宠物图片…」**（支持白底或透明宠物立绘）。
  2. 若要直接支持普通生活照一键生成，请确认第 ① 步风格化服务方式（例如由用户授权配置 Gemini / OpenAI 图像编辑 API Key，或本地部署小模型），再继续推进 **剪贴板仓鼠**、**桌面水族馆** 与 **桌面城市**。




## 2026-12-13 · 自主活动版已接入 Windows 客户端

用户明确要求免点击、无操作时也自己活动。现用 [LayPaw.exe](../build/laypaw_win/LayPaw.exe)，已替换原启动位置并保留旧构建备份，主源码在 apps/laypaw_win。此前关于启动 LayPaw-PhotoImport.exe 的说明只适用于旧构建。

- Cursor Grok 4.7 Extra High Fast 在隔离目录编写行走轨迹及测试。其命令执行受限，Codex 在本地完成集成、构建、回归和验收。合入时保留了同期的多宠物切换与导入流程。未开云端 GPU。
- 新增 life.rs、travel.rs、motion.rs、demo.rs 和内嵌资源。复用项目已有橘子专用步态和其他姿势。支持双向散步、张望、玩耍、打盹、醒来伸展。按实际位移选帧，点击和拖动可打断，右键“自主活动”可关闭。
- [复现与验收说明](ALIVE.md) 包含具体命令、限制、测试证据和 [无输入演示](../build/alive/Juzi-live.gif)。24 项 Rust 测试通过。真实 Windows 计时器测试中位移 538 px、八帧齐全、到达后坐下。旧 3D 基线检查通过，Windows 符号链接测试仍因权限跳过。
- 仅橘子有完整自动步态，其他角色没有通用自动行走。个别动作切换仍较快，下一轮可补转身、从坐姿到站立及趴下的衔接帧。未实测物理多显示器、真实锁屏恢复和长时待机性能。

---

## 2026-12-13 · 自主活动整合构建与 Colab GPU 第 ① 步端到端实测

- **实际执行者与决策来源**：Antigravity（用户明确询问利用 Google Colab GPU 补全真实照片第 ① 步，并随后明确回复「授权你停止」以释放占用并发槽位的已有 T4 会话；同时保留免操作自主活动与多宠导入。未调用 Cursor / Codex，未修改 `art/`、`baseline/`、`viewer/`、`experiments/a100/` 与 `experiments/mesh/`）。
- **本轮交付与集成文件**：
  - Windows 客户端整合构建：[LayPaw-Alive.exe](../build/laypaw_win/LayPaw-Alive.exe)（合入自主活动 `life.rs` / `physics.rs` / `renderer.rs` 与多宠热切换/本地导入；因既有 [LayPaw.exe](../build/laypaw_win/LayPaw.exe) 在桌面运行未强杀覆盖，独立输出 `LayPaw-Alive.exe`）。
  - Colab 第 ① 步流水线：[colab_worker.py](../tools/colab_pet/colab_worker.py)、[run_colab_pet.py](../tools/colab_pet/run_colab_pet.py)、[README.md](../tools/colab_pet/README.md)（阶段 1 免费 CPU `0 CCU/h` + `colab dfs mount` 缓存权重到 Google Drive；阶段 2 临时 GPU 串行加载 `BiRefNet` 与 `SDXL-Turbo` 避免 12.7 GB 内存 T4 OOM 断连，`finally` 强制停止临时会话并输出 [billing_report.json](../build/colab_pet_test/billing_report.json)）。
  - 风格化扩展接口：[stylizer.py](../tools/pet_pipeline/stylizer.py) 新增 `ColabL4Stylizer`（离线直通仍为默认路径）。
  - Colab 实拍导入样本：`calico_colab_raw`（BiRefNet 发丝抠图）与 `calico_colab_plush`（SDXL-Turbo 柔化立绘 + 本地合成闭眼/叼信），位于 `build/laypaw_win/assets/pets/`。
- **已验证命令与实测结果**：
  1. Colab 阶段 1（免费 CPU `laypaw-dl`，`0 CCU/h`）：将 `ZhengPeng7/BiRefNet` 与 `stabilityai/sdxl-turbo` FP16 组件缓存至 `/content/drive/MyDrive/LayPaw-Dev/models_25d/`（`BiRefNet/config.json` 405 B、`sdxl-turbo/model_index.json` 685 B、`sdxl-turbo/unet/diffusion_pytorch_model.fp16.safetensors` 5,135,149,760 B），完成后已自动停止 `laypaw-dl`。
  2. Colab 阶段 2（先经用户授权释放占位 T4 会话；`--gpu L4` 在 240s 分配超时后切换 `--gpu T4` `1.17 CCU/h` 跑通）：
     - 命令：`python -B -X utf8 tools/colab_pet/run_colab_pet.py --skip-cache --gpu T4 --image build/pet_pipeline_test/samples/calico_photo.png --out-dir build/colab_pet_test`
     - 结果：Tesla T4 运行 `241.1s`（`total_s=157.74s`，其中 `BiRefNet` 加载 `13.3s`、原图抠图 `3.45s`、`SDXL-Turbo` 加载 `135.0s`、推理 `4.93s`），峰值显存 `7661.2 MB`；理论计费 `0.0783 CCU`，余额 `395.24 -> 395.23 CCU`（API 差值 `0.01 CCU`）。首次 `strength=0.60` 试跑（消耗 `0.05 CCU`）因橘纹漂移及闭眼未闭合已调优弃用。
     - `colab sessions` 与 `colab usage` 终检：`No active sessions found on server.`，`Active assignments: 0`，`Usage rate: 0.00/hr`，`Current balance: 395.23 compute units`（全仓库未记录任何邮箱、GaiaId、OAuth Client ID 或令牌）。
  3. 导入与原生渲染：`import_pet.py` 导入 `calico_colab_raw`（`confidence=0.98`）与 `calico_colab_plush`（`confidence=0.628`）；`LayPaw-Alive.exe --smoke-test`：
     - `calico_colab_raw`：`SMOKE_TEST_OK pet=calico_colab_raw size=256x256 tray_added=true last_render_ms=2.915 working_set_mb=24.08 private_mb=12.89`
     - `calico_colab_plush`：`SMOKE_TEST_OK pet=calico_colab_plush size=256x256 tray_added=true last_render_ms=4.231 working_set_mb=24.08 private_mb=12.90`
  4. `LayPaw-Alive.exe --pet juzi --timer-test`：`WM_TIMER_TEST elapsed=6.07 ticks=167 travel_px=575 frames=8 actual_window_ok=true settled=true`。
  5. `cargo test --locked --manifest-path apps/laypaw_win/Cargo.toml`：`test result: ok. 23 passed; 0 failed; 0 ignored`。
  6. `python -B -X utf8 tools/pet_pipeline/test_pipeline.py`：跨宠绑定、单图合成及异常恢复均通过。
  7. `python -B -X utf8 tools/verify.py`：`Offline checks passed. No GPU, desktop app or visual quality tested.`（仅 `SKIP symlink archive fixture unavailable`）。
- **视觉证据与诚实分项判断**：
  - 全链路对照图：[compare_colab_photo_to_alive.png](../build/colab_pet_test/compare_colab_photo_to_alive.png)（含室内原图、[BiRefNet 抠图](../build/colab_pet_test/raw_matted.png)、[SDXL-Turbo 柔化立绘](../build/colab_pet_test/plush_idle.png) 及 `LayPaw-Alive.exe` 待机/摸头渲染）。
  - **视觉质量观察**：
    - `BiRefNet` 抠图效果优秀，木地板/米色墙与白色胸毛、胡须、尾巴完全分离，100% 保留真猫神态。
    - `SDXL-Turbo (strength=0.40, steps=5)` 柔化立绘保留了三花斑块且摸头闭眼 `^ ^` 对齐准确，但瞳色略偏暖黄并在左侧眼角带出轻微细黑线；`calico_colab_raw` 在直接合成闭眼时受耳周深色虎斑干扰，右侧（观众视角）眼皮遮盖偏高未完全闭合，仍可用 [calibrate.html](../build/laypaw_win/calibrate.html) 手动微调眼框中心或继续优化 `auto_rig.py` 深斑眼部抗干扰。
  - **独立判断**：技术正确性 **通过**；轻量性能（`2.9–4.2 ms/帧`、`24.08 MB` 工作集）**达标**；复杂实拍转绘视觉体验**基本可用但高对比花斑猫眼部自动对齐与风格化保真仍有打磨空间**；整体**尚未达最终可发布状态**（首版桌宠与其余三大模块仍待完善）。
- **建议的下一步**：
  1. 若浏览器端此前开着自动重连的 Colab 标签页，建议检查并关闭，以免空出槽位后后台继续自动占用 GPU 配额。
  2. 在桌面关掉旧进程后运行 [LayPaw-Alive.exe](../build/laypaw_win/LayPaw-Alive.exe) 实机体验橘子自主散步，并通过右键菜单切换 `三花(Colab原图抠图)` / `三花(Colab柔化立绘)`；下一步可按 [V1.md](V1.md) 优化花斑猫眼部锚点抗干扰并推进 **剪贴板仓鼠**、**桌面水族馆**、**桌面城市**。


---

## 2026-12-13 · 彻底清理历史基线与云端缓存，聚焦「照片 → 活体 2.5D 桌宠」第一步

- **实际执行者与决策来源**：Antigravity（用户明确拍板聚焦第一步「用户宠物照片 → 像真猫一样活在桌面的 2.5D 桌宠」，选定以 `flow.google.com` 试制关键动作并指令「彻底清理掉，包括之前搭建的 Colab 缓存」；未调用 Cursor / Codex）。
- **彻底清理项**：
  1. **Colab / Google Drive 清理**：启动免费 CPU 会话 `laypaw-clean`（`0 CCU/h`）挂载 Drive，删除 `/content/drive/MyDrive/LayPaw-Dev`（共释放 `7,385,785,982` 字节，含早期 A100 缓存与 `models_25d`），确认 `LayPaw*` 残留为空；同时释放期间重连占位的 T4 会话，未留活跃云端算力。
  2. **本地仓库清理**：删除 `art/`、`baseline/`、`viewer/`、`experiments/`（含 `a100/`、`art_proto/`、`mesh/`）、旧 `build/` 全部历史测试产物与旧脚本 `docs/REPRODUCE.md`、`tools/rebuild_mesh.py`、`tools/prepare_pet_pack.py`、`tools/compose_pet_preview.py`、`tools/pet_pipeline/compose_pipeline_compare.py`。
  3. **当前新样本**：用户上传的 5 张蓝白英短照片（含 4 张多角度生活照 + 1 张高质量棚拍参照图）已暂存本地 `build/my_cat/`（不写入文档或交付源码）。
- **同步重构**：
  - [test_pipeline.py](../tools/pet_pipeline/test_pipeline.py) 改为完全自包含的合成宠物图验证（不再依赖已删除的 `art/`），保留 `left` / `right` / `none` 尾型与异常保护测试。
  - [verify.py](../tools/verify.py)、[AGENTS.md](../AGENTS.md)、[README.md](../README.md) 已同步精简为围绕「第一步：照片定制活体桌宠」的检查与协作规范。
- **下一步**：
  - 使用 `flow.google.com`（Veo 首尾帧）围绕用户蓝白英短棚拍图生成首批闭环活体动作片段，配合透明发丝抠像与轻量透明帧包接入 `apps/laypaw_win/`，验证「像本人 + 像活在桌面」的实机效果。

---

## 2026-12-13 · 蓝白英短首版「Flow 视频生成 + BiRefNet 批抠图 + 原生透明帧包引擎」打样完成

- **实际执行者与决策来源**：Antigravity（含 `browser` 代理操作 `flow.google.com`、Colab T4 临时批处理抠图与 Rust 原生 Win32 客户端开发；严格遵循不写入私人邮箱/账号 ID 规范）。
- **新增与改动文件**：
  - 原生多片段透明帧包播放器：[clips.rs](../apps/laypaw_win/src/clips.rs)、[asset.rs](../apps/laypaw_win/src/asset.rs)、[motion.rs](../apps/laypaw_win/src/motion.rs)、[win32.rs](../apps/laypaw_win/src/win32.rs)、[main.rs](../apps/laypaw_win/src/main.rs)（零新增 Cargo 依赖；内存保存压缩 PNG 帧并按单帧解码缓存，支持 `Idle -> Action -> Idle` 首尾帧无跳变自主轮播、抚摸触发 `Pet` 片段、拖拽摇晃与飘心粒子）。
  - 批处理视频发丝抠图流水线：[matte_clips_worker.py](../tools/colab_pet/matte_clips_worker.py)、[run_matte_clips.py](../tools/colab_pet/run_matte_clips.py)（使用无 Drive 挂载的临时 Colab T4 会话加载 `ZhengPeng7/BiRefNet` FP16，对全部 288 帧做 `1024×1024` 抠像 + 首尾循环 3 帧时序平滑 + 边缘灰底去污 + 全局联合紧致包围盒居中落地裁切至 `320×320` RGBA PNG，结束后 `finally` 自动停止会话）。
  - 本机产出的活体桌宠构建与预览证据：[LayPaw.exe](../build/laypaw_win/LayPaw.exe)、`build/laypaw_win/assets/pets/my_cat/`（含 `clips.json` 与 `clips/{idle_breathe,idle_yawn_look,pet_happy}/` 共 288 帧）、[contact_sheet.png](../build/my_cat/clips/contact_sheet.png)、[matte_check.png](../build/my_cat/matte_check.png)、[my_cat_live_demo.gif](../build/my_cat/my_cat_live_demo.gif)、[matte_billing.json](../build/my_cat/matte_billing.json)。
- **已验证命令与实测结果**：
  1. `flow.google.com`（`Veo 3.1 - Lite`，`720p`，`9:16`，`8s`，24 fps，首尾帧均锁定蓝白英短棚拍基准图）：生成并下载 `idle_breathe.mp4`、`idle_yawn_look.mp4`、`pet_happy.mp4` 三段无缝闭环短片（每段 192 帧）。
  2. Colab T4 批量 BiRefNet 抠图（`run_matte_clips.py`，`12 fps` 共 288 帧）：运行 `261.0s`（`total_s=170.05s`，推理 `127.71s`，峰值显存 `2781.2 MB`）；理论 `0.0848 CCU`，余额 `394.91 -> 394.88 CCU`（接口差值 `0.03 CCU`）；`colab sessions` 与 `colab usage` 终检确认 `No active sessions found on server.`、`Active assignments: 0`、`Usage rate: 0.00/hr`。
  3. `cargo test --locked --manifest-path apps/laypaw_win/Cargo.toml`：`test result: ok. 25 passed; 0 failed; 0 ignored`（零警告，含 `clips.rs` 2 项新单测）。
  4. `cargo build --locked --release --manifest-path apps/laypaw_win/Cargo.toml`：零警告构建 [LayPaw.exe](../build/laypaw_win/LayPaw.exe)。
  5. `build\laypaw_win\LayPaw.exe --pet my_cat --smoke-test | Out-String`：`SMOKE_TEST_OK pet=my_cat size=256x256 tray_added=true last_render_ms=0.919 working_set_mb=48.77 private_mb=37.79`。
  6. `build\laypaw_win\LayPaw.exe --pet juzi --timer-test | Out-String`：`WM_TIMER_TEST elapsed=6.04 ticks=139 travel_px=292 frames=8 actual_window_ok=true settled=true`。
  7. `python -B -X utf8 tools/verify.py`：`OK python syntax checked (13 files under tools/)`、`VERIFY_OK clean Step-1 checks passed.`。
- **分项判断与当前边界（诚实报告）**：
  - **技术正确性与轻量化性能**：均**达标**（`my_cat` 单帧 `0.919 ms`、常驻工作集 `48.77 MB`、无操作自主播眨眼甩尾与哈欠动作、摸头无缝切开心眯眼舔舌并飘爱心）。
  - **视觉质量**：毛边与白面罩、小黑鼻、左前腿灰斑还原极高；深/浅壁纸（`#1e2128` / `#f4f1eb`）下主体干净，深色壁纸边缘尚留极轻微浅色轮廓柔光但无块状灰底残留。
  - **当前未补动作与后续状态**：本轮首批打样含「待机呼吸眨眼摇尾」「歪头打哈欠」「摸头开心眯眼」3 段原地活体动作，**尚未补齐蓝白英短的侧面散步 / 趴睡动作片段**，也尚未将“自动调外部参考图生图 + 视频生成”封装进面向普通用户的一键界面（暂未达公开发布状态）。
- **建议的下一步**：
  1. 在桌面双击 [LayPaw.exe](../build/laypaw_win/LayPaw.exe) 实机体验蓝白英短（已设为默认宠物，不点它也会自己呼吸眨眼甩尾并时不时歪头打哈欠；鼠标摸头会开心眯眼吐舌头）。
  2. 若认可当前“真猫活体质感”，下一步补做 **「多生活照一致性生成侧面走动 + 趴下蜷睡枢纽帧 → Flow 首尾帧视频 → 自动打包」**，并补全任意用户上传照片一键化流水线。

---

## 2026-12-13 · 无裁切宽画幅 `16:9` 8 动作活体升级与 GitHub 推送

- **实际执行者与决策来源**：Antigravity（含 `browser` 代理操作 `flow.google.com`、Colab T4 批抠图与 Rust 客户端升级；遵循安全规范未写入任何邮箱、账号 ID、凭据或私照）。
- **核心问题定位与修复**：
  - **1. 消除「局限在方框里、像一张图片被切边」问题**：原 `studio_ref.jpg` (`4:5`) 贴近左右底边，经 `9:16` 视频生成后左下尾缘存在平直截断。现改为先在 Flow 用 `Nano Banana 3` 生成 `16:9` 四周大留白基准姿态图（坐姿枢纽 `hub_sit_wide` + 侧面走动枢纽 `hub_walk_wide`，`2720×1530`），再用 `Veo 3.1 - Lite` 输出 8 段 `16:9`（`1280×720`）宽画幅短片并按坐姿组/走动组分群裁切至 `384×384` RGBA PNG，实测全帧边界最大透明度 `max_border_alpha = 0`（无任何直边裁切）。同时在足底增加柔光接地阴影，默认尺寸提升至 `384px`（支持右键切换 `192/256/320/384/448px`）。
  - **2. 免操作自主存活与 8 种动作**：在 [clips.rs](../apps/laypaw_win/src/clips.rs) 重构流式按需解码（`384×384` 全套 8 动作 640 帧常驻工作集反而降至 `26.25 MB`）、`0.22s` 状态切换淡入淡出，以及洗牌袋自主行为调度器：无需点击即可自主循环 `idle_breathe`（呼吸眨眼甩尾），随机穿插 `yawn_stretch`（大伸懒腰打哈欠）、`groom_paw`（舔爪洗脸）、`play_pounce`（直立扑空气）、`curious_look`（歪头张望）、`nap_sleep`（揣手打盹）以及 `walk_cycle`（调用 [travel.rs](../apps/laypaw_win/src/travel.rs) 规划真实桌面水平散步并支持左右转向）；摸头无缝触发 `pet_happy` 吐舌开心与飘心粒子。
- **改动文件与构建证据**：
  - 核心代码：[clips.rs](../apps/laypaw_win/src/clips.rs)、[config.rs](../apps/laypaw_win/src/config.rs)、[life.rs](../apps/laypaw_win/src/life.rs)、[win32.rs](../apps/laypaw_win/src/win32.rs)、[matte_clips_worker.py](../tools/colab_pet/matte_clips_worker.py)、[run_matte_clips.py](../tools/colab_pet/run_matte_clips.py)。
  - 交付可执行文件与默认配置：[LayPaw-V2.exe](../build/laypaw_win/LayPaw-V2.exe)（因旧 `LayPaw.exe` 仍在用户桌面运行中未强杀覆盖，新版以 `LayPaw-V2.exe` 输出）、[laypaw_config.json](../build/laypaw_win/laypaw_config.json)（已默认指向 `my_cat`、`384px`、开启自主活动）。
  - 视觉证据：[contact_sheet_v2.png](../build/my_cat/v2/contact_sheet_v2.png)、[matte_check_v2.png](../build/my_cat/v2/matte_check_v2.png)（海洋青/深色/浅色壁纸三对照）、[my_cat_v2_showcase.gif](../build/my_cat/my_cat_v2_showcase.gif)。
- **已验证命令与结果**：
  1. Colab T4 批量 BiRefNet 抠图（[matte_billing.json](../build/my_cat/v2/matte_billing.json)）：`640` 帧运行 `444.0s`（峰值显存 `5119.0 MB`），计费差值 `0.08 CCU`（余额 `394.57 -> 394.49 CCU`）；`colab sessions` 与 `colab usage` 终检确认无任何活跃会话（`Active assignments: 0`，`Usage rate: 0.00/hr`）。
  2. `cargo test --locked --manifest-path apps/laypaw_win/Cargo.toml`：`25 passed; 0 failed`（零警告）。
  3. `build\laypaw_win\LayPaw-V2.exe --smoke-test | Out-String`：`SMOKE_TEST_OK pet=my_cat size=384x384 tray_added=true last_render_ms=2.192 working_set_mb=26.25 private_mb=14.68`。
  4. `build\laypaw_win\LayPaw-V2.exe --pet juzi --timer-test | Out-String`：`WM_TIMER_TEST elapsed=6.02 ticks=184 travel_px=985 frames=8 actual_window_ok=true settled=true`。
  5. `python -B -X utf8 tools/verify.py`：`VERIFY_OK clean Step-1 checks passed.`。
- **诚实视觉记录与下一步**：
  - 其余 7 个动作四边完全留白无裁切；唯 `play_pounce` 直立最高点时耳尖略触及原始 720p 顶部边沿（属跳起极值帧）。整体已达到高还原真猫自主活体桌面体验，其余模块（水族馆/城市/仓鼠与任意照片一键自动生成链路）待后续继续开发，尚不作全功能正式版宣称。
