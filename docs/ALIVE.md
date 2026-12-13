# 橘子自主活动版

## 体验

运行 [LayPaw.exe](../build/laypaw_win/LayPaw.exe)。它有透明小窗和托盘图标，保持离线即可。已启动时无需再开一份。橘子默认会自主活动，静置约两秒便开始第一次散步。右键可以切换“自主活动”、暂停动画、打盹、切换宠物或退出。

- 散步时小窗沿当前位置水平移动，八张迈步画面按实际步程切换。接近当前显示器边缘时优先朝空间充足的方向走。
- 会自己观察四周、坐下、伸懒腰、展示爪垫。自然小睡约 6 到 14 秒后会醒来。手动打盹、叼信、暂停属于主动指定状态，此时不会擅自起身。
- 点击或拖拽能打断动作。松手后等几秒就会重新安排活动。若只想留在原地，取消“自主活动”即可。开关会保存到程序旁的 laypaw_config.json。
- 普通坐姿用原画分层，走动由八帧侧身序列实现，部分姿势之间直接切换。只沿水平方向走，尚不会跳上窗口。完整动作仅适配内置橘子。三花猫、柯基和其他导入形象沿用各自原有渲染。
- [22 秒预览](../build/alive/Juzi-live.mp4) 与 [GIF](../build/alive/Juzi-live.gif) 由同一套调度器和绘制代码离线导出，使用固定随机种子与演示背景。桌面实际上是透明的，每次启动的活动顺序会变化。

## 给接手开发者

唯一维护入口是 apps/laypaw_win。主程序已整合照片导入原型的多宠物逻辑。LayPaw-PhotoImport.exe 是较早的独立构建。单独复制新版 LayPaw.exe 也能运行内置橘子，使用照片导入功能还需要相应工具和依赖。导入的第三方宠物包应使用独立 ID，juzi 为内置角色保留。

| 目录或代码 | 作用 |
| --- | --- |
| [pack](../apps/laypaw_win/pack/) | 编译时内嵌的待机分层、八个步态与五个特殊姿势 |
| [life.rs](../apps/laypaw_win/src/life.rs) | 无输入调度、视线、间隔、起步、休息、自动唤醒 |
| [travel.rs](../apps/laypaw_win/src/travel.rs) | 单段水平位移、边界、起停和按移动距离计算步态 |
| [motion.rs](../apps/laypaw_win/src/motion.rs) | 透明像素、左右镜像和姿势选择 |
| [win32.rs](../apps/laypaw_win/src/win32.rs) | 计时器、实际窗口坐标、托盘、交互优先级和实机检查 |
| [demo.rs](../apps/laypaw_win/src/demo.rs) | 固定种子，无鼠标输入的可复现演示 |

在项目根目录执行以下 PowerShell 命令。Windows Rust 工具链首次构建需获取 Cargo.lock 锁定的库。已有缓存时可加 --offline。真实计时器测试会临时打开一只测试猫，约六秒后自行退出。

~~~powershell
cargo test --locked --manifest-path apps/laypaw_win/Cargo.toml
cargo build --locked --release --manifest-path apps/laypaw_win/Cargo.toml
$exe = (Resolve-Path -LiteralPath .\apps\laypaw_win\target\release\laypaw.exe).Path
Start-Process -FilePath $exe -ArgumentList '--pet','juzi','--timer-test' -Wait -NoNewWindow
Start-Process -FilePath $exe -ArgumentList '--pet','juzi','--smoke-test' -Wait -NoNewWindow
~~~

导出预览时需 FFmpeg。下方 22 秒无压缩帧流约占 608 MB，可在编码完成后清理本次生成的临时文件。

~~~powershell
New-Item -ItemType Directory -Force -Path build/alive | Out-Null
Start-Process -FilePath $exe -ArgumentList '--pet','juzi','--export-life','build/alive/demo.bgra' -Wait -NoNewWindow
ffmpeg -f rawvideo -pixel_format bgra -video_size 768x300 -framerate 30 -i build/alive/demo.bgra -an -c:v libx264 -crf 15 -pix_fmt yuv420p -movflags +faststart build/alive/demo.mp4
~~~

## 本轮验收

- [单元测试](../build/alive/tests.txt) 24 项全部通过。包括 16 组种子各 200 秒无操作模拟、自动睡醒、打断与重新规划、三种尺寸镜像、负坐标副屏、异常时间步长和非橘子形象保护。
- [真实窗口测试](../build/alive/timer-test.txt) 约 6 秒，移动 538 像素，8 帧全部出现，GetWindowRect 实际位置与计划一致，移动后重新坐下。无需注入任何鼠标或键盘事件。
- [窗口与资源检查](../build/alive/smoke-test.txt) 覆盖创建托盘、暂停和锁屏标志冻结、清理退出。另用命令行分别加载 [三花](../build/alive/calico_cat.txt) 和 [柯基](../build/alive/corgi_dog.txt) 的原有渲染。未完成多屏实机、真实锁屏恢复、照片导入对话框及十分钟常驻性能验收。
