# CareerCraft 前端架构评估与演进建议

> 评估日期：2026-07-20

## 结论

推荐保留 **PySide6 桌面壳 + Web 前端** 的产品形态，但停止继续维护单文件 HTML，改为：

```text
PySide6 桌面壳
  └─ QWebEngineView
      └─ Vite 构建的模块化前端
          └─ Frontend API Adapter
              ├─ DesktopAdapter -> QWebChannel
              └─ WebAdapter     -> HTTP API（未来可选）
                  └─ Python application services
                      └─ SQLite / LLM / 文件系统
```

这条路线能保留当前已经工作的 Python 服务、SQLite、本地文件、PDF 导出和密钥存储，同时显著改善开发体验、界面一致性、可测试性和未来 Web 化能力。

当前不建议立即改成纯原生 Qt，也不建议立刻把产品迁移成浏览器 Web 服务。真正需要替换的是单文件前端和同步式桥接封装，不是 WebView 这一产品形态本身。

## 当前状态

### 已有基础

- 桌面入口为 `python -m src.main_webview`。
- PySide6 `QWebEngineView` 加载本地 HTML。
- `QWebChannel` 将 Python API 暴露给 JavaScript。
- Python 侧已有清晰的 Service、Model、LLM 和导出模块。
- 核心数据使用本地 SQLite，符合个人职业资料的隐私定位。

### 主要问题

1. `prototype/ui-prototype.html` 已达到约 120KB、2839 行。
2. CSS、八个页面的 HTML、全局状态、渲染函数、桥接调用和错误处理全部在一个文件中。
3. 大量内联 `onclick` 和字符串拼接模板，使重构和安全审查困难。
4. 页面通过全局变量共享状态，没有统一状态模型和请求生命周期。
5. QWebChannel 调用散落在每个页面函数中，UI 与桌面运行环境强耦合。
6. Bridge 方法很多，但数据契约依赖手写 JSON 字符串，缺少前端类型约束。
7. Python API 使用线程池把异步服务包装为同步调用。长时间 LLM 任务仍然不容易取消、观察或上报阶段进度。
8. Google Fonts 和 ECharts 使用外部 CDN，与本地优先和离线可用目标冲突。
9. HTML 文件名仍带有 `prototype`，但实际上已经成为生产 UI，职责边界不清晰。
10. 目前缺少组件测试、前端单元测试和真实桥接契约测试。

## 方案比较

| 方案 | 用户体验 | 开发效率 | 复用 Web | Python 集成 | 包体和资源 | 风险 | 建议 |
|---|---|---|---|---|---|---|---|
| 继续单文件 HTML + WebView | 中 | 低 | 低 | 高 | 较高 | 技术债持续增加 | 不建议 |
| PySide6 + Vite 模块化前端 | 高 | 高 | 高 | 高 | 较高 | 迁移可渐进 | **推荐** |
| PySide6 + Qt Quick/QML | 高 | 中低 | 无 | 高 | 中 | 前端需重写 | 特殊场景可选 |
| 纯 PySide6 Widgets | 中 | 低 | 无 | 高 | 中 | 文档编辑体验受限 | 不建议 |
| FastAPI + 浏览器 Web | 高 | 高 | 原生 | 中 | 服务部署 | 隐私、账号、文件权限复杂 | 中长期可选 |
| Tauri + Web 前端 + Python sidecar | 高 | 中 | 高 | 中低 | 通常较轻 | Rust/IPC/打包链新增 | 暂不建议 |
| Electron + Web 前端 + Python sidecar | 高 | 高 | 高 | 中低 | 大 | 双运行时和 IPC 复杂 | 暂不建议 |

## 各方案分析

### 方案 A：PySide6 + Vite 模块化前端

建议作为下一阶段目标。

优点：

- 不改 Python 领域服务和本地数据模型。
- 保留桌面文件选择、剪贴板、安全存储、PDF 导出和系统浏览器能力。
- HTML/CSS 能继续提供优秀的文档编辑和简历预览体验。
- Vite 可把模块化源码构建为静态资源，再由 `QWebEngineView` 加载。
- 通过 Adapter 隔离 QWebChannel 后，同一套页面未来可以接 HTTP API。
- 可以逐页迁移，旧页面和新页面可在一段时间内共存。

成本：

- 引入 Node 构建步骤。
- 需要建立前端目录、类型契约、测试和资源打包流程。
- QWebEngine 仍会增加桌面包体。

适合当前项目的原因：Python 后端价值已经较高，前端主要问题是工程化不足，不是渲染能力不足。

### 方案 B：Qt Quick/QML 原生 App

优点：

- 与 Qt 的模型、信号、线程和桌面能力结合更自然。
- 启动、键盘操作、系统菜单和无障碍可以更接近原生应用。
- 不需要浏览器 DOM 和 QWebChannel。

缺点：

- 当前 HTML 页面几乎需要全部重写。
- 文档排版、Markdown、简历预览和富文本编辑的开发成本更高。
- Web 版无法复用。
- QML 人才和生态规模小于主流 Web 前端。

适用条件：产品未来高度依赖原生窗口、多窗口、系统托盘、全局快捷键、拖放和复杂桌面模型，并明确不需要 Web 版。

### 方案 C：纯 Web HTML 应用

建议把它作为可演进能力，而不是当前立即迁移目标。

可采用 FastAPI 暴露应用服务，浏览器加载同一套 Vite 前端。

优点：

- 用户无需安装，更新集中。
- 易于跨设备访问和团队协作。
- 前端技术栈和测试体系成熟。

缺点：

- 本地 SQLite、文件导入导出和密钥存储需要重新设计。
- 需要账号、鉴权、服务端数据库、上传存储、日志、备份和合规策略。
- 职业经历属于敏感数据，云端化会显著提高安全责任。
- LLM 成本、并发、队列和限流从单用户问题变为平台问题。

适用条件：明确要做多设备同步、SaaS、团队协作或商业化在线服务。

### 方案 D：Tauri 或 Electron

它们能承载现代 Web 前端，但对当前项目没有明显的净收益。

- Tauri 会引入 Rust 壳和 Python sidecar，跨进程协议、进程生命周期和打包复杂度上升。
- Electron 会同时携带 Chromium、Node 和 Python，包体与内存通常更高。
- 两者都无法直接消除 Python 服务依赖，除非将大量后端逻辑重写。

只有在团队已决定以 Web/TypeScript 为主、Python 退化为独立 sidecar 或远程服务时，才值得重新评估。

## 推荐目标架构

### 前端目录

```text
frontend/
  src/
    app/
    components/
    pages/
      home/
      experiences/
      personas/
      resume/
      jobs/
      skills/
      learning/
      settings/
    api/
      contract.ts
      desktop-adapter.ts
      web-adapter.ts
    styles/
      tokens.css
      base.css
      components.css
    state/
  public/
  tests/
  index.html
  package.json
  vite.config.ts
```

### Python 边界

```text
src/ui/
  webview/
    webview_window.py
    bridge.py
    api_handler.py
    contracts.py
```

`contracts.py` 定义稳定的请求和响应结构。Bridge 只负责：

- 参数验证。
- 调用 application service。
- 将结构化结果送回前端。
- 发出任务进度、完成和失败信号。

Bridge 不负责业务判断、页面文案或展示格式。

### API Adapter

页面只调用统一接口：

```ts
interface CareerApi {
  listExperiences(): Promise<Experience[]>;
  saveExperience(input: ExperienceInput): Promise<Experience>;
  generateResume(input: GenerateResumeInput): Promise<ResumeResult>;
  matchJob(input: MatchJobInput): Promise<JobMatchResult>;
}
```

桌面版由 `DesktopAdapter` 把回调式 QWebChannel 转成 Promise。未来 Web 版由 `WebAdapter` 请求 `/api/*`。页面和组件不直接访问 `window.pybridge`。

## 用户操作优化

架构优化不能只解决代码组织，还应解决实际操作路径。

### 全局

- 保留现有八个功能入口，但按用户任务形成三个组：资料、求职、成长。
- 增加全局命令入口，可搜索页面和常用动作。
- 页面切换后保留每页滚动位置与未提交草稿。
- 所有长任务支持阶段提示、取消和重试。
- 危险操作使用明确确认，普通保存尽量自动保存或提示未保存状态。

### 经历库

- 左侧列表、右侧详情编辑，减少反复打开和返回。
- 支持键盘上下选择、快捷新建和搜索。
- 保存成功后保持当前位置，不刷新整页。

### 简历

- 采用控制区与纸张预览双栏。
- 模板、角色和导出动作集中到同一工具栏。
- 生成前说明将使用哪些经历，生成后支持差异查看。

### 岗位匹配

- 按“岗位信息 -> 匹配证据 -> 缺口 -> 下一步”组织。
- 原始 JD 保持可查看，不让分数替代证据。
- 匹配和简历重述使用同一任务状态系统。

## 分阶段实施

### 第 0 阶段：当前批次

- 落地 `DESIGN.md` 视觉 Token。
- 只修改 CSS，不改变功能和桥接。
- 建立当前 UI 的回归基线。

### 第 1 阶段：拆分但不换框架

预计工作量：2 到 4 个开发日。

- 将 CSS、HTML 模板和 JavaScript 拆成独立文件。
- 建立 `api/desktop-adapter.js`，集中所有 `window.pybridge` 调用。
- 把内联 `onclick` 改成统一事件绑定。
- 把远程字体和前端依赖改成本地资源。
- 保持构建方式和行为不变。

### 第 2 阶段：Vite + TypeScript

预计工作量：5 到 10 个开发日。

- 创建模块化前端工程。
- 优先迁移首页、经历库和简历页。
- 定义 TypeScript 数据契约。
- 加入单元测试、组件测试和静态检查。
- 使用构建产物替换 `prototype/ui-prototype.html`。

框架可选 React、Vue 或 Lit。若团队没有偏好，建议 React 或 Vue。关键决策不是框架品牌，而是组件化、类型契约和 Adapter 边界。

### 第 3 阶段：异步任务协议

预计工作量：3 到 6 个开发日。

- 为 LLM、导入、匹配、生成和导出建立统一任务 ID。
- Python 通过 Signal 推送 `started/progress/completed/failed/cancelled`。
- 前端提供统一任务状态、取消、重试和错误恢复。
- 避免 UI 为每个业务流程重复实现加载逻辑。

### 第 4 阶段：可选 Web 版

- 在 Adapter 接口稳定后增加 FastAPI transport。
- 先做本机回环地址模式，验证同一前端脱离 QWebChannel 的能力。
- 只有在产品明确需要云端使用时，再建设账号、云数据库和对象存储。

## 验收指标

- 单个前端源码文件不超过约 500 行，生成文件除外。
- 页面组件不直接访问 `window.pybridge`。
- 每个长任务都有加载、取消、失败和重试状态。
- 页面刷新或切换不会意外丢失编辑草稿。
- 关键路径可以用键盘完成。
- 前端可以在模拟 Adapter 下独立运行和测试。
- 桌面构建不依赖运行时 CDN。
- Python 服务测试继续通过，桥接契约有独立测试。

## 参考资料

- [Qt WebChannel JavaScript API](https://doc.qt.io/qtforpython-6/overviews/qtwebchannel-javascript.html)
- [Qt for Python](https://doc.qt.io/qtforpython-6/)
- [Vite production build](https://vite.dev/guide/build.html)
- [FastAPI documentation](https://fastapi.tiangolo.com/)

