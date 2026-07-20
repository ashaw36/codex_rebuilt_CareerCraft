# CareerCraft UX 修复批次完成记录

> 日期：2026-07-20
>
> 状态：✅ 已完成
>
> 对应提交：`81ec8ef`、`cde9b49`、`7342748`、`ad4587e`
>
> 最近记录的回归基线：149 项测试全部通过

本文原为 5 项修改任务清单。相关修改已经落地，现保留为验收与追溯记录，不再作为待办清单。

## 完成内容

### 1. 修复岗位删除

- 修复 UUID 直接拼入 `onclick` 导致的 JavaScript 语法错误。
- 使用安全的字符串序列化传递岗位 ID。
- 确认删除动作通过 `pybridge.deleteJob` 调用后端，并在成功后刷新列表。

涉及文件：`prototype/ui-prototype.html`

### 2. 修复经历重述 lazy-load 异常

- 查询重述结果时预加载关联的 `experience`。
- 保存后重新查询 ORM 对象，避免 Session 关闭后触发延迟加载。
- API 序列化层增加防御性处理，避免单条异常破坏整个响应。

涉及文件：

- `src/services/jd_reframe_engine.py`
- `src/ui/webview/api_handler.py`

### 3. 补齐岗位描述和技能匹配

- 匹配详情返回并展示用户提交的岗位描述。
- JobMatcher 使用 LLM 提取 JD 技能要求。
- LLM 不可用或响应异常时，降级为 `parsed_skills` 和文本关键词匹配。
- 修复技能抽取结果为空及数组越界防护问题。

涉及文件：

- `src/services/job_matcher.py`
- `src/ui/webview/api_handler.py`
- `prototype/ui-prototype.html`

### 4. 简化岗位列表

- 移除岗位列表前的分数圆圈。
- 清理不再使用的雷达图和状态圆圈 CSS/JavaScript。

涉及文件：`prototype/ui-prototype.html`

### 5. 简化学习路径页面

- 仅保留“全部来源”和“刷新列表”。
- 按 `created_at` 倒序展示，最新记录优先。
- 移除只显示前三项的限制，完整展示学习资源。

涉及文件：`prototype/ui-prototype.html`

## 验证

历史验收命令：

```bash
.venv/bin/pytest tests/ -q
```

历史结果：`149 passed`。后续修改应重新执行当前 README 中的测试命令，不应把该历史结果视为永久有效。

## 后续任务入口

当前项目没有单独维护中的根级待办清单。新任务应创建新的任务记录或 Issue；项目状态和变更历史统一查看 [`INDEX.md`](INDEX.md)。
