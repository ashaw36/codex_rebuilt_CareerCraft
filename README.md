# CareerCraft Agent

> 本地优先、角色档案驱动的个人职业智能体。

CareerCraft 将个人经历沉淀为可复用的数据资产，并围绕不同职业角色完成简历生成、岗位匹配、经历定向重述、技能差距分析和学习路径推荐。

## 当前状态

- 版本：`0.1.0`（Alpha）
- 当前阶段：Sprint 13 已完成，正在进行稳定性与体验打磨
- 唯一桌面入口：`python -m src.main_webview`
- 当前测试基线：149 项（最近一次已记录的完整回归全部通过）
- UI 架构：PySide6 WebView + HTML/JavaScript；旧原生页面已经移除

> 测试数量是最近一次已验证基线，不代表每个环境都已重新执行。当前变更应以本机测试结果和 Git 历史为准。

## 主要能力

- **经历资产库**：手动、对话式或批量导入经历，支持 Markdown、文本、JSON、PDF 和 Word。
- **多角色档案**：用同一套经历构建 AI PM、销售、架构师等不同职业叙事。
- **角色化简历**：按 Fit Score 筛选和排序经历，支持 5 套模板、Markdown/PDF 导出及对话式调优。
- **岗位解析与匹配**：解析 JD、计算匹配度、识别已匹配与缺失技能并跟踪投递状态。
- **JD 定向重述**：针对具体岗位改写经历，并支持人工编辑、重置和重新生成。
- **技能图谱与学习路径**：内置技能节点和学习资源，可从技能差距生成学习建议。
- **多 Provider LLM**：支持通义千问及其他 OpenAI 兼容服务，可配置 Provider、Base URL 和模型名。
- **本地优先**：SQLite 保存业务数据，API Key 通过安全存储管理，核心数据无需服务端。

## 快速开始

### 环境要求

- Python 3.11 或 3.12
- Windows 桌面环境（当前主要运行目标）
- 可选：通义千问或 OpenAI 兼容 API Key；部分规则与 Mock 测试不需要真实 Key

### 安装

PowerShell：

```powershell
python -m venv .venv
.\.venv\Scripts\Activate.ps1
python -m pip install -e ".[dev]"
```

Linux/WSL：

```bash
python3 -m venv .venv
source .venv/bin/activate
python -m pip install -e ".[dev]"
```

### 运行

```bash
python -m src.main_webview
```

首次启动会在 `~/.careercraft/` 创建配置和 SQLite 数据库。建议在应用的“设置”页面管理 Provider 和 API Key，不要把密钥提交到仓库。

### 测试

```bash
python -m pytest tests/ -q
```

仅运行不依赖 WebEngine 图形环境的测试：

```bash
python -m pytest tests/ --ignore=tests/ui/webview -q
```

### 构建 Windows 应用

```powershell
.\build.ps1
```

构建脚本会在打包前执行测试；产物位于 `dist/`。具体参数见脚本内帮助。

## 配置

主要配置文件为 `~/.careercraft/config.yaml`。示例：

```yaml
llm_providers:
  - name: tongyi
    api_key: ""
    base_url: "https://dashscope.aliyuncs.com/compatible-mode/v1"
    default_model: "qwen-max"
    fallback_models: ["qwen-plus", "qwen-turbo"]
    enabled: true
default_llm_provider: "tongyi"
```

`api_key` 通常由应用的安全存储单独保存，配置文件中保持为空是正常行为。

## 项目结构

```text
career-agent/
├── src/
│   ├── main_webview.py          # 唯一应用入口
│   ├── config/                  # 设置与 Provider 配置
│   ├── models/                  # SQLAlchemy ORM、数据库初始化和迁移
│   ├── llm/                     # LLM 路由、重试和 Prompt
│   ├── services/                # 经历、画像、简历、岗位、学习路径服务
│   ├── ui/webview/              # QWebChannel Bridge 与 API 适配层
│   └── ui/templates/resume/     # 简历模板
├── prototype/ui-prototype.html # WebView 前端
├── tests/                       # 单元、集成和端到端测试
├── _bmad-output/                # PRD、架构、Epic 和 Sprint 历史产物
├── INDEX.md                     # 项目全景与变更索引
├── TASK.md                      # 最近一批任务的完成记录
└── build.ps1                    # Windows 打包脚本
```

## 核心数据流

```text
文件/文本/对话
      ↓
经历库 → 角色档案 → 角色化简历
                    ↓
JD 解析 → 岗位匹配 → 经历定向重述
                    ↓
               技能差距 → 学习路径
```

## 文档说明

- [`INDEX.md`](INDEX.md)：当前项目全景、功能状态和完整变更索引。
- [`TASK.md`](TASK.md)：2026-07-20 UX 修复批次的完成记录。
- [`_bmad-output/planning-artifacts/prd/PRD_v1.0.md`](_bmad-output/planning-artifacts/prd/PRD_v1.0.md)：需求基线；部分实现细节已由后续 Sprint 调整。
- [`_bmad-output/planning-artifacts/architecture/ARCH_v1.0.md`](_bmad-output/planning-artifacts/architecture/ARCH_v1.0.md)：架构基线；入口和 UI 形态以本 README 与代码为准。
- [`REPORT_2026-07-18.md`](REPORT_2026-07-18.md)：历史审查快照，不代表当前状态。

当文档冲突时，优先级为：当前代码与测试 → README/INDEX → 最新 Sprint 记录 → PRD/架构基线 → 历史报告。

## 已知限制

- Alpha 阶段主要面向单用户、本地桌面使用。
- Boss 直聘等站点的自动采集可能受登录、反爬策略和页面结构变化影响。
- 学习资源链接来自预置数据，外部页面可能失效。
- 旧数据库只通过轻量内置迁移补列，尚未引入 Alembic 等完整迁移系统。
- WebView 测试依赖 Qt WebEngine 和可用的图形环境。

## License

MIT
