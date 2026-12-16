# Cubex

Cubex 是一个用 Rust 2024 开发的异型魔方模拟器项目。目标是让人和 AI 在同一套规则下尝试复原，让观众看到一次试转如何变成猜想、实验、短公式和可复现的教程。

在项目根目录运行 `cargo run` 启动经典三阶。魔方由六次平面切割生成。运行 `cargo test --workspace` 检查几何、转动、回放、拾取和图片导出。

- 拖动色块转层，短距离试转后松手会回弹。拖动空白处或按住右键拖动可改变视角，滚轮缩放。
- 按 R、L、U、D、F、B 转动外层，M、E、S 转动中层。按住 Shift 反向转动。记号跟随魔方的坐标轴，右上角的方向标随视角更新。
- 打乱会从复原态开始做 20 步随机转动。用 Ctrl+Z 撤销，Ctrl+Shift+Z 重做。macOS 使用 Command。复原会清空记录。
- 转动结束后点击「导出 PNG」，当前局面会以当前朝向自动居中，保存到工作目录，文件名为 `cubex-时间戳.png`。图片为 1600 × 1600 透明背景。

界面内嵌基于思源黑体的中文字体子集 CubexCN，使用 [SIL OFL 1.1](assets/OFL.txt) 许可。

## pCubes 元数据

从项目根目录运行以下命令，用 Python 3.8+ 标准库导出 UTF-8 JSON 目录。

```sh
python3 tools/import_pcubes.py ../pCubes/Puzzles > catalog.json
```

每条记录的 `source` 是相对于输入目录的路径。原始文件版本保存在 `version`，`fields` 下各字段均为字符串数组，保留多条菜单和链接。缺少 Interface 或菜单的文件列在 `skipped`，解析失败的文件列在 `errors` 且命令返回非零状态。工具只读取 XML 元数据，不执行魔方脚本。
