# CareerCraft Tauri 重构需求追踪矩阵

状态定义：`baseline` 已有能力必须等价迁移，`complete` 已有但需补强，`new` BMAD 已规划但旧版未完成，本次必须实现。

| ID | 需求 | 状态 | 目标模块 | 验收测试 |
|---|---|---|---|---|
| CC-FR-001 | 中英文自然语言经历结构化、确认/编辑/拒绝、原文不覆盖 | baseline | experience, llm | EXP-001, UI-E2E-001 |
| CC-FR-002 | 经历 CRUD、倒序、时间冲突警告 | baseline | experience, db | EXP-002, DB-COMP-002 |
| CC-FR-003 | Markdown/TXT/JSON/PDF/DOCX 导入 | baseline | documents, experience | DOC-IN-001..010, IMP-001..008 |
| CC-FR-004 | 多角色 CRUD/切换，删除角色不删经历 | baseline | persona | PER-001..005 |
| CC-FR-005 | Fit Score、解释、人工覆盖/重置、影响排序 | baseline | persona, matching | FIT-001..006 |
| CC-FR-006 | 5 套角色化简历、预览、Markdown/PDF 导出 | baseline | resume, documents | RES-001..008, PDF-OUT-001..008 |
| CC-FR-007 | 对话式调优、确认、撤销/恢复 | new | resume, llm | RES-009..014 |
| CC-FR-008 | 多 Provider、fallback、重试、流式、角色首选模型 | complete | llm, settings | LLM-001..012 |
| CC-FR-009 | 中英文 JD 粘贴解析、保留原文、角色选择 | baseline | jobs, llm | JOB-001..004 |
| CC-FR-010 | 0–100 匹配与分项，50/25/15/10 算法契约 | baseline | matching | MATCH-001..008 |
| CC-FR-011 | 岗位保存与投递状态跟踪 | baseline | jobs | JOB-005..009 |
| CC-FR-012 | JD 定向重述、事实隔离、编辑/重置/重生成 | baseline | reframe, llm | REF-001..008 |
| CC-FR-013 | 岗位描述、已匹配/缺失技能、技能详情，不复刻雷达图 | baseline | matching, skills | GAP-001..004 |
| CC-FR-014 | 51 节点、层级/前置/关联/别名、搜索、资源、自定义技能 CRUD | new | skills | SKILL-001..010 |
| CC-FR-015 | skill/JD Gap 学习路径、每技能至少 3 项、真实 URL 与来源 | baseline | learning, llm | LEARN-001..008 |
| CC-FR-016 | 学习状态跟踪，完成项一键转经历 | new | learning, experience | LEARN-009..014 |
| CC-FR-017 | 增删假设技能并实时重算匹配提升 | new | matching | WHATIF-001..006 |
| CC-FR-018 | 同角色至少 5 个简历版本、差异对比 | new | resume | RES-015..020 |
| CC-FR-019 | 空数据首次启动引导 | baseline | frontend | UI-E2E-001 |
| CC-FR-020 | 用户主动 URL 采集、登录辅助、失败手动粘贴 | complete | crawler | CRAWL-001..010 |
| CC-FR-021 | Provider 回显但 Key 不回显、增删保存、即时生效、测试连接 | baseline | settings, secrets | SEC-001..008, UI-E2E-010 |
| CC-FR-022 | 外部资源受控复制/打开与 Toast | baseline | system, frontend | UI-E2E-009, SEC-006 |
| CC-FR-023 | 原位识别旧 SQLite、备份、版本迁移、失败恢复 | new | db, recovery | DB-GOLD-001, DB-MIG-004..005 |
| CC-FR-024 | Win10/11 一次安装、图标启动、升级/卸载/回滚 | new | release | PKG-001..012 |

## 非功能门禁

| ID | 要求 | 门禁 |
|---|---|---|
| CC-NFR-001 | UI 本地操作 ≤500ms、角色切换 ≤3s、JD ≤10s、简历 ≤30s、1000 经历查询 ≤500ms | 性能基准必须通过 |
| CC-NFR-002 | 长任务不冻结，支持开始/进度/完成/失败/取消 | TASK-001..006 |
| CC-NFR-003 | WAL、事务回滚、崩溃不损坏、迁移可恢复 | DB-MIG 全通过 |
| CC-NFR-004 | 本地优先，断网 CRUD/预览可用 | OFFLINE-001..004 |
| CC-NFR-005 | AI 不篡改原文、关键输出确认、日志不泄露内容 | AI-SAFE-001..006 |
| CC-NFR-006 | 无 Python/Qt/内置 Chromium/CDN，签名安装和更新 | PKG 全通过 |
| CC-NFR-007 | 中文 UTF-8、键盘、加载/空/错误状态、错误不暴露堆栈 | UI-E2E/A11Y 全通过 |

## 安全与隐私门禁

- CC-SEC-001：API Key 仅 Windows Credential Manager，不允许明文 fallback。
- CC-SEC-002：发送给 LLM 的数据范围必须提示并最小化。
- CC-SEC-003：完成威胁模型；数据库加密作为明确决策，不以模糊文案代替。
- CC-SEC-004：自动备份、版本迁移、保留策略、恢复测试。
- CC-SEC-005：采集仅限用户主动 URL，限速、URL 校验、手动降级。
- CC-SEC-006：Tauri capability 和 command 白名单、CSP、无远程脚本、生产禁 DevTools。

## 已作废的历史实现约束

- PySide6、Qt WebEngine、PyInstaller、Playwright Chromium 不再是生产技术约束。
- Gap 雷达图已被最新产品决定删除。
- 外链默认复制链接；若改为打开，必须显式 allowlist。
- “149 tests passed”只作历史参考，新门禁以本目录测试计划为准。

