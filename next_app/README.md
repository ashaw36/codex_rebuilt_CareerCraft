# CareerCraft Next

这是与原版本隔离的下一代实现工作区。原项目文件保持不变，所有架构演进先在本目录验证。

## 当前状态

已完成第一阶段基线：

- 复制现有 Python 服务、数据模型、桥接、前端和测试。
- 将单文件前端拆为 HTML、CSS 和 JavaScript 静态资源。
- 保持所有原页面 ID、事件函数和 QWebChannel 方法不变。
- 移除运行时 Google Fonts 与 ECharts CDN。
- 新增 `DesktopCareerApi` Promise Adapter 骨架。
- 新增 `started/progress/completed/failed/cancelled` 任务状态协议骨架。
- 生产环境默认关闭 Qt WebEngine DevTools。
- 新增路径无关的 Windows `onedir` 构建入口。

已完成第二阶段桥接解耦：

- 33 个页面桥接方法全部改由 `DesktopCareerApi` 转发。
- 页面运行代码不再直接引用 `window.pybridge`。
- 保留兼容回调层，避免迁移期间改变现有功能。
- 新增 Promise 式 `invoke()`、`startTask()` 与 `cancelTask()`。
- Python Bridge 新增白名单后台任务入口和任务状态 Signal。
- 前端统一处理任务开始、进度、完成、失败和取消状态。
- 新增独立的 JavaScript Adapter 契约测试。

已完成第三阶段长任务迁移：

- 简历生成与 Markdown 导出。
- PDF 导出。
- 对话式简历调优。
- JD 解析与岗位匹配。
- JD 定向经历重述。
- PDF/Word 文件导入。
- 学习路径生成。
- LLM 连接测试。
- 以上流程均通过后台线程执行，不再在 Qt UI Slot 中同步等待。

## 目录

```text
next_app/
├─ prototype/
│  ├─ ui-prototype.html
│  └─ assets/
│     ├─ styles/app.css
│     └─ js/
│        ├─ app.js
│        └─ api/desktop-adapter.js
├─ src/
├─ tests/
├─ build.py
├─ build.ps1
└─ DESIGN.md
```

## 开发运行

使用独立 Windows 虚拟环境：

```powershell
cd next_app
py -3.11 -m venv .venv
.\.venv\Scripts\python.exe -m pip install -e ".[dev]"
.\.venv\Scripts\python.exe -m src.main_webview
```

需要打开 DevTools 时：

```powershell
$env:CAREERCRAFT_DEVTOOLS = "1"
.\.venv\Scripts\python.exe -m src.main_webview
```

## 构建

```powershell
.\build.ps1
```

构建产物使用 `onedir`，随后再包装为签名的 MSIX 或 EXE 安装器。当前阶段不使用 `onefile`。

## 当前可运行发布包

```text
release/CareerCraftAgent-0.1.0-win64/
  CareerCraftAgent.exe
  Start CareerCraft.bat
```

用户无需安装 Python。双击 `CareerCraftAgent.exe` 或 `Start CareerCraft.bat` 即可运行。

当前实测：

- 安装后目录：约 637.3 MB。
- ZIP 下载包：约 253.7 MB。
- Windows 冻结产物启动冒烟通过。
- 自动化测试：150 passed，1 skipped。

该版本是功能完整的 Qt WebEngine 稳定基线。后续 WebView2 PoC 以显著降低包体为目标，但不得替代本基线，除非功能、离线和恢复测试全部通过。

## 下一步

1. 按页面拆分 `app.js`，再迁移到 Vite + TypeScript。
2. 为任务取消补充服务层协作式取消，不强杀运行中的线程。
3. 为并发任务增加独立状态区域，避免共享加载遮罩互相覆盖。
4. 在干净 Windows 10/11 VM 构建 Qt WebEngine、WebView2 和 localhost PWA 三套 PoC。
5. 根据体积、启动、内存、离线和恢复指标选择最终桌面壳。

## 隔离约束

- 不从本目录反向覆盖原项目。
- 新架构通过验证后，按明确迁移计划合并。
- 在 Adapter 完成前，不新增直接 `window.pybridge` 调用。
