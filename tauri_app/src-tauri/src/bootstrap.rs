use crate::infra::db::Database;
use crate::interface::{commands::*, tasks::TaskRegistry, tauri as system_commands};
use std::sync::Mutex;
use tauri::{Emitter, Manager};

#[tauri::command]
fn health() -> crate::error::Envelope<system_commands::HealthResponse> {
    system_commands::health()
}

#[tauri::command]
fn version() -> crate::error::Envelope<system_commands::VersionResponse> {
    system_commands::version()
}

fn task_id() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    format!(
        "task-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )
}

fn run_operation(
    operation: &str,
    payload: Option<serde_json::Value>,
    cancel: &crate::infra::llm::CancellationToken,
) -> serde_json::Value {
    let envelope = match operation {
        "generate_resume" => generate_resume(payload),
        "chat_refine_resume" => {
            crate::interface::commands::resume_commands::chat_refine_resume_with_cancel(
                payload, cancel,
            )
        }
        "reframe_resume" => crate::interface::commands::reframe_resume_with_cancel(payload, cancel),
        "generate_learning_path" => get_learning_path(payload),
        "export_resume_pdf" => export_resume_pdf(payload),
        "import_file" => import_file(payload),
        "import_experiences" => import_experiences(payload),
        "test_llm_connection" => test_llm_connection(payload),
        "parse_jd" => payload
            .and_then(|v| {
                v.get("jdText")
                    .and_then(serde_json::Value::as_str)
                    .map(str::to_owned)
            })
            .map(parse_jd)
            .unwrap_or_else(|| {
                crate::error::Envelope::error(
                    crate::error::ErrorCode::Validation,
                    "jdText is required",
                )
            }),
        _ => crate::error::Envelope::unsupported(operation),
    };
    serde_json::to_value(envelope).unwrap_or_else(|_|serde_json::json!({"success":false,"error":{"code":"INTERNAL","message":"task result serialization failed"}}))
}

#[tauri::command]
fn start_background_task(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    payload: Option<serde_json::Value>,
) -> crate::error::Envelope<serde_json::Value> {
    let value = payload.unwrap_or_else(|| serde_json::json!({}));
    let Some(operation) = value
        .get("operation")
        .and_then(serde_json::Value::as_str)
        .map(str::to_owned)
    else {
        return crate::error::Envelope::error(
            crate::error::ErrorCode::Validation,
            "operation is required",
        );
    };
    let task_payload = value.get("payload").cloned();
    let id = task_id();
    let (event, cancel) = match state.tasks.register(id.clone(), operation.clone()) {
        Ok(value) => value,
        Err(message) => {
            return crate::error::Envelope::error(crate::error::ErrorCode::Unavailable, message)
        }
    };
    let _ = app.emit("careercraft://task", &event);
    let worker_id = id.clone();
    std::thread::spawn(move || {
        use crate::application::llm_orchestration::Cancellation;
        let value = run_operation(&operation, task_payload, &cancel);
        let state = app.state::<AppState>();
        let current = state.tasks.get(&worker_id);
        let event = if cancel.is_cancelled()
            || current
                .as_ref()
                .is_some_and(|x| x.state == crate::interface::tasks::TaskState::Cancelled)
        {
            current.unwrap_or(crate::interface::tasks::TaskEvent {
                task_id: worker_id.clone(),
                operation: operation.clone(),
                state: crate::interface::tasks::TaskState::Cancelled,
                progress: None,
                result: None,
                error: None,
            })
        } else if value.get("success").and_then(serde_json::Value::as_bool) == Some(true) {
            crate::interface::tasks::TaskEvent {
                task_id: worker_id.clone(),
                operation: operation.clone(),
                state: crate::interface::tasks::TaskState::Completed,
                progress: Some(100.0),
                result: value.get("data").cloned(),
                error: None,
            }
        } else {
            let error = value
                .get("error")
                .cloned()
                .and_then(|v| serde_json::from_value(v).ok());
            crate::interface::tasks::TaskEvent {
                task_id: worker_id.clone(),
                operation: operation.clone(),
                state: crate::interface::tasks::TaskState::Failed,
                progress: None,
                result: None,
                error,
            }
        };
        state.tasks.update(event.clone());
        let _ = app.emit("careercraft://task", &event);
    });
    crate::error::Envelope::ok(serde_json::json!({"taskId":id}))
}

#[tauri::command]
fn get_background_task(
    state: tauri::State<'_, AppState>,
    payload: Option<serde_json::Value>,
) -> crate::error::Envelope<serde_json::Value> {
    let id = payload
        .as_ref()
        .and_then(|v| v.get("taskId"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    match state.tasks.get(id) {
        Some(v) => crate::error::Envelope::ok(serde_json::to_value(v).unwrap_or_default()),
        None => crate::error::Envelope::error(crate::error::ErrorCode::NotFound, "task not found"),
    }
}
#[tauri::command]
fn cancel_background_task(
    app: tauri::AppHandle,
    state: tauri::State<'_, AppState>,
    payload: Option<serde_json::Value>,
) -> crate::error::Envelope<serde_json::Value> {
    let id = payload
        .as_ref()
        .and_then(|v| v.get("taskId"))
        .and_then(serde_json::Value::as_str)
        .unwrap_or("");
    match state.tasks.cancel(id) {
        Some(v) => {
            let _ = app.emit("careercraft://task", &v);
            crate::error::Envelope::ok(serde_json::to_value(v).unwrap_or_default())
        }
        None => crate::error::Envelope::error(crate::error::ErrorCode::NotFound, "task not found"),
    }
}
#[tauri::command]
fn list_backups(_payload: Option<serde_json::Value>) -> crate::error::Envelope<serde_json::Value> {
    crate::infra::db::list_backups()
        .map(|v| serde_json::to_value(v).unwrap_or_default())
        .into()
}
#[tauri::command]
fn create_backup(_payload: Option<serde_json::Value>) -> crate::error::Envelope<serde_json::Value> {
    crate::infra::db::create_runtime_backup()
        .map(|v| serde_json::to_value(v).unwrap_or_default())
        .into()
}
#[tauri::command]
fn restore_backup(payload: Option<serde_json::Value>) -> crate::error::Envelope<serde_json::Value> {
    let value = payload.unwrap_or_default();
    let Some(name) = value.get("name").and_then(serde_json::Value::as_str) else {
        return crate::error::Envelope::error(
            crate::error::ErrorCode::Validation,
            "backup name is required",
        );
    };
    crate::infra::db::stage_restore_backup(name)
        .map(|_| serde_json::json!({"staged":true,"restartRequired":true}))
        .into()
}

pub struct AppState {
    pub database: Mutex<Database>,
    pub tasks: TaskRegistry,
}

fn startup_trace(message: &str) {
    let Some(path) = std::env::var_os("CAREERCRAFT_STARTUP_TRACE") else {
        return;
    };
    use std::io::Write;
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = writeln!(file, "{message}");
    }
}

fn visible_startup_error(message: &str, backup_dir: &std::path::Path) {
    let text = format!(
        "CareerCraft 无法启动。\n\n{message}\n\n备份目录：{}",
        backup_dir.display()
    );
    eprintln!("{text}");
    #[cfg(windows)]
    unsafe {
        use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK};
        let body = text
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        let title = "CareerCraft 启动失败"
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>();
        MessageBoxW(
            std::ptr::null_mut(),
            body.as_ptr(),
            title.as_ptr(),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub fn run() {
    startup_trace("run:start");
    let Some(home) = dirs::home_dir() else {
        visible_startup_error("无法找到用户主目录。", std::path::Path::new("未知"));
        return;
    };
    startup_trace(&format!("home:{}", home.display()));
    let db_path = home.join(".careercraft").join("career.db");
    let backup_dir = home.join(".careercraft").join("backups");
    if let Err(error) = crate::infra::db::apply_pending_restore(&db_path) {
        visible_startup_error(&format!("无法应用待恢复的备份：{error}"), &backup_dir);
        return;
    }
    startup_trace("restore:ok");
    let database = match Database::open_and_migrate(&db_path) {
        Ok(v) => v,
        Err(error) => {
            visible_startup_error(&format!("数据库校验或迁移失败：{error}"), &backup_dir);
            return;
        }
    };
    startup_trace("database:ok");
    if let Err(error) = crate::infra::db::configure_runtime_path(&db_path) {
        visible_startup_error(&format!("数据库运行时初始化失败：{error}"), &backup_dir);
        return;
    }
    startup_trace("runtime:ok");
    startup_trace("tauri:build");
    tauri::Builder::default()
        .manage(AppState {
            database: Mutex::new(database),
            tasks: TaskRegistry::default(),
        })
        .invoke_handler(tauri::generate_handler![
            health,
            version,
            start_background_task,
            get_background_task,
            cancel_background_task,
            list_backups,
            create_backup,
            restore_backup,
            get_experiences,
            save_experience,
            delete_experience,
            get_personas,
            get_persona_by_id,
            create_persona,
            update_persona,
            delete_persona,
            get_experiences_with_fit_score,
            update_fit_score,
            generate_resume,
            export_resume_pdf,
            chat_refine_resume,
            list_resume_versions,
            diff_resume_versions,
            restore_resume_version,
            get_settings,
            save_settings,
            test_llm_connection,
            import_experiences,
            import_file,
            parse_jd,
            match_job,
            list_jobs,
            delete_job,
            get_job_matches,
            update_match_status,
            reframe_resume,
            get_reframe_results,
            update_reframe,
            reset_reframe,
            get_learning_path,
            get_learning_paths_by_source,
            get_skill_graph,
            get_skill_resources,
            search_skills,
            list_custom_skills,
            create_custom_skill,
            update_custom_skill,
            delete_custom_skill,
            simulate_skill_what_if,
            update_learning_progress,
            complete_learning_to_experience,
            reset_fit_score,
            delete_provider,
            open_external_url,
            collect_job_url
        ])
        .run(tauri::generate_context!())
        .expect("failed to run CareerCraft");
}
