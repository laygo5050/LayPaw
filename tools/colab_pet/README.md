# LayPaw Colab 真实照片抠图与绒毛桌宠化流水线

面向 Google Colab 的真实室内宠物照片第 ① 步预处理工具：利用 `ZhengPeng7/BiRefNet` 做发丝级主体抠图（`raw_matted.png`），并通过 `stabilityai/sdxl-turbo` 生成纯白背景下的柔化 2.5D 立绘（`plush_idle.png`）；摸头闭眼与叼信表情由本地 `tools/pet_pipeline/import_pet.py` 基于同一张立绘自动合成，确保花色一致并导入 Windows 2.5D 客户端。

## 两阶段低消耗架构

1. **阶段 1（免费 CPU · `0 CCU/h`）**：启动临时会话 `laypaw-dl`，通过 `colab dfs mount` 静默挂载 Google Drive，将 `ZhengPeng7/BiRefNet` 与 `stabilityai/sdxl-turbo` 的 FP16 组件缓存到 `/content/drive/MyDrive/LayPaw-Dev/models_25d/`，完成后立即停止 `laypaw-dl`。
2. **阶段 2（临时 GPU · 默认 `L4` `1.71 CCU/h`，可选 `T4` `1.17 CCU/h`）**：启动临时会话 `laypaw-l4`（或 `laypaw-t4`），以 `--readonly` 挂载 Drive 缓存并串行加载 `BiRefNet` 与 `SDXL-Turbo` 执行推理（避免标准 T4 内存溢出），取回 `raw_matted.png`、`plush_idle.png` 与 `colab_meta.json`，在 `finally` 块中强制停止该临时会话并输出 `billing_report.json` 计费对账。

> 注意：未经授权不会修改、复用或停止账号上既有的其他 Colab 会话；阶段 2 需要账号当前没有其他活跃 GPU 会话占用并发配额。

## 常用命令

完整两阶段运行（首次缓存 + L4 GPU 推理）：

```bash
python -B -X utf8 tools/colab_pet/run_colab_pet.py --image build/pet_pipeline_test/samples/calico_photo.png --out-dir build/colab_pet_test
```

Drive 模型已缓存时跳过阶段 1（可选 `--gpu L4` 或 `--gpu T4`）：

```bash
python -B -X utf8 tools/colab_pet/run_colab_pet.py --skip-cache --gpu L4 --image build/pet_pipeline_test/samples/calico_photo.png --out-dir build/colab_pet_test
```

推理完成后导入本地桌宠资产包（原图抠图或柔化立绘均可）：

```bash
python -B -X utf8 tools/pet_pipeline/import_pet.py --image build/colab_pet_test/plush_idle.png --name "三花(Colab柔化立绘)" --pet-id calico_colab_plush --out-root build/laypaw_win/assets/pets
```
