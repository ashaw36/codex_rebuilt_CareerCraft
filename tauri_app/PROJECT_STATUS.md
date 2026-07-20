# CareerCraft Tauri 重构状态

## 当前门禁

- [x] BMAD/代码/测试审计
- [x] 需求追踪矩阵冻结
- [x] 开发任务清单冻结
- [x] 测试与发布门禁冻结
- [x] ADR-001 批准
- [x] WP0 行为冻结资产完成
- [x] WP1 Tauri/typed bridge 与 53 命令契约完成
- [x] WP2 旧 9 表黄金库迁移、备份恢复 PoC 通过
- [x] 八页面与真实后台任务纵切通过
- [x] 中文 PDF、Markdown、DOCX/PDF 导入 PoC 通过
- [x] 全功能迁移完成（不含下方公网发布外部门槛）
- [x] 独立架构、代码与安全复审通过
- [x] 功能、覆盖率、NSIS 安装/卸载/重装验收通过
- [ ] Authenticode、签名 Updater 与回滚
- [ ] 干净 Windows 10/11、WebView2 缺失/损坏、SmartScreen/Defender 实机矩阵
- [ ] 交互式桌面会话中的窗口可见性与冷启动 p50/p95（当前自动工具运行于非交互提升会话）

## 代理所有权

| 工作流 | 所有者 | 文件范围 | 状态 |
|---|---|---|---|
| 平台与数据库 | platform_db_dev / architect_review | `src-tauri` 平台/infra/interface/Cargo | 已完成并复审 |
| 行为契约与领域 | domain_contract_dev | `contracts`, `fixtures`, domain/application | 已完成并复审 |
| 前端 | frontend_dev | Vite 配置、`src`, frontend tests | 已完成并复审 |
| 安全与发布 | exe_architecture_reassessment / resume_docs_dev | 安全边界、文档、NSIS | 代码门禁完成；签名/VM 待外部条件 |
| 总体架构与合并 | 主代理 | docs、共享 schema、接线、门禁 | 已完成内部 Preview 验收 |

## 变更规则

1. 需求 ID 不得删除，只能补充来源或验收测试。
2. 数据 schema、command contract、Cargo 根配置由主代理合并。
3. 代理不得修改所有权以外的共享文件。
4. 每个工作包必须附测试；无测试视为未完成。
5. PoC 未过 Go/No-Go 门槛前，不删除旧 Python 基线。
