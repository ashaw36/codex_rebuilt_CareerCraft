//! Resume commands (CC-FR-006/007/018). AI suggestions are never applied unless
//! the caller explicitly sends `confirm: true`; generated versions are immutable.

use crate::{
    application::{
        ports::{ExperienceRepository, PersonaRepository},
        resumes::choose_template,
    },
    domain::{
        entities::ExperienceType,
        resume::{
            diff, ResumeEntry, ResumeHeader, ResumeRenderData, ResumeTemplate, ResumeVersion,
        },
    },
    error::{AppError, Envelope},
    infra::{
        documents::{DocumentExporter, MarkdownExporter, SystemFontPdfExporter},
        repositories::{
            SqliteExperienceRepository, SqlitePersonaRepository, SqliteResumeVersionRepository,
        },
    },
};
use rusqlite::Connection;
use serde_json::{json, Value};
use std::sync::atomic::{AtomicU64, Ordering};
static NEXT_ID: AtomicU64 = AtomicU64::new(1);
fn id() -> String {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|v| v.as_nanos())
        .unwrap_or(0);
    format!(
        "resume-{}-{nanos}-{}",
        std::process::id(),
        NEXT_ID.fetch_add(1, Ordering::Relaxed)
    )
}
fn connection() -> Result<Connection, AppError> {
    crate::infra::db::open_runtime_connection()
}
fn required<'a>(value: &'a Value, key: &str) -> Result<&'a str, AppError> {
    value
        .get(key)
        .and_then(Value::as_str)
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| AppError::Validation(format!("{key} is required")))
}
fn outcome(value: Result<Value, AppError>) -> Envelope<Value> {
    value.into()
}
fn resume_error(error: crate::domain::resume::ResumeError) -> AppError {
    AppError::Validation(format!("{error:?}"))
}

fn build(persona_id: &str) -> Result<ResumeRenderData, AppError> {
    let connection = connection()?;
    let personas = SqlitePersonaRepository::new(&connection);
    let persona = personas
        .get(persona_id)
        .map_err(AppError::from)?
        .ok_or_else(|| AppError::NotFound("persona".into()))?;
    let experiences = SqliteExperienceRepository::new(&connection)
        .list_confirmed(&persona.user_id)
        .map_err(AppError::from)?;
    let mut skills = Vec::new();
    let mut work = Vec::new();
    let mut education = Vec::new();
    for item in experiences
        .into_iter()
        .take(persona.max_experiences as usize)
    {
        skills.extend(item.skills_demonstrated.clone());
        let period = match (&item.start_date, &item.end_date) {
            (Some(start), Some(end)) => Some(format!("{start} – {end}")),
            (Some(start), None) => Some(format!("{start} – Present")),
            _ => None,
        };
        let entry = ResumeEntry {
            source_experience_id: item.id,
            title: item.title,
            organization: item.organization,
            period,
            summary: if item.raw_description.trim().is_empty() {
                None
            } else {
                Some(item.raw_description)
            },
            achievements: item.structured_achievements,
            skills: item.skills_demonstrated,
        };
        if matches!(
            item.kind,
            ExperienceType::Education | ExperienceType::Certification
        ) {
            education.push(entry);
        } else {
            work.push(entry);
        }
    }
    let mut data = ResumeRenderData {
        header: ResumeHeader {
            full_name: persona.name,
            headline: persona.identity_statement.unwrap_or_default(),
            ..Default::default()
        },
        summary: persona.career_narrative,
        experience: work,
        education,
        skills,
        ..Default::default()
    };
    data.normalize();
    data.validate().map_err(resume_error)?;
    Ok(data)
}

fn render_version(version: &ResumeVersion) -> Result<Value, AppError> {
    let markdown = MarkdownExporter
        .export(version.template, &version.data)
        .map_err(|error| AppError::Unavailable(format!("resume render failed: {error:?}")))?;
    let difference = if let Some(parent_id) = &version.parent_id {
        let c = connection()?;
        SqliteResumeVersionRepository::new(&c).get(parent_id)?.map(|parent|{let d=diff(&parent,version);json!({"headerChanged":d.header_changed,"summaryChanged":d.summary_changed,"experienceAdded":d.experience_added,"experienceRemoved":d.experience_removed,"experienceChanged":d.experience_changed,"skillsAdded":d.skills_added,"skillsRemoved":d.skills_removed})})
    } else {
        None
    };
    Ok(
        json!({"versionId":version.id,"personaId":version.persona_id,"revision":version.revision,"parentId":version.parent_id,"diffFromParent":difference,
        "template":version.template.id(),"markdown":String::from_utf8(markdown).map_err(|_|AppError::Internal)?}),
    )
}
fn save(version: ResumeVersion) -> Result<ResumeVersion, AppError> {
    let c = connection()?;
    SqliteResumeVersionRepository::new(&c).save(&version)
}
fn latest(persona_id: &str) -> Result<Option<ResumeVersion>, AppError> {
    let c = connection()?;
    SqliteResumeVersionRepository::new(&c).latest(persona_id)
}
fn get_version(id: &str) -> Result<Option<ResumeVersion>, AppError> {
    let c = connection()?;
    SqliteResumeVersionRepository::new(&c).get(id)
}

pub fn generate_resume(payload: Option<Value>) -> Envelope<Value> {
    outcome((|| {
        let payload = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let persona_id = required(&payload, "personaId")?;
        let template = choose_template(
            payload
                .get("template")
                .and_then(Value::as_str)
                .unwrap_or("modern"),
        )
        .map_err(resume_error)?;
        let version = save(ResumeVersion {
            id: id(),
            persona_id: persona_id.into(),
            label: "Generated resume".into(),
            template,
            revision: 0,
            data: build(persona_id)?,
            parent_id: None,
            created_at: "local".into(),
        })?;
        render_version(&version)
    })())
}

pub fn chat_refine_resume(payload: Option<Value>) -> Envelope<Value> {
    chat_refine_resume_with_cancel(payload, &crate::infra::llm::CancellationToken::default())
}
pub(crate) fn chat_refine_resume_with_cancel(
    payload: Option<Value>,
    cancel: &crate::infra::llm::CancellationToken,
) -> Envelope<Value> {
    chat_refine_resume_with_generator(payload, cancel, |persona, prompt, cancel| {
        super::generate_for_persona(persona, prompt, cancel)
    })
}
fn chat_refine_resume_with_generator<F>(
    payload: Option<Value>,
    cancel: &crate::infra::llm::CancellationToken,
    generator: F,
) -> Envelope<Value>
where
    F: Fn(Option<&str>, String, &crate::infra::llm::CancellationToken) -> Result<String, AppError>,
{
    outcome((|| {
        let payload = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let persona_id = required(&payload, "personaId")?;
        let instruction = required(&payload, "instruction")?;
        let base = latest(persona_id)?
            .ok_or_else(|| AppError::NotFound("generate a resume before refining it".into()))?;
        if matches!(
            instruction.trim().to_lowercase().as_str(),
            "undo" | "restore" | "撤销" | "恢复"
        ) {
            let target = base
                .parent_id
                .as_ref()
                .and_then(|parent| get_version(parent).ok().flatten())
                .ok_or_else(|| AppError::NotFound("no previous resume version".into()))?;
            let restored = save(ResumeVersion {
                id: id(),
                revision: 0,
                parent_id: Some(base.id),
                label: "Restored resume".into(),
                created_at: "local".into(),
                ..target
            })?;
            return render_version(&restored);
        }
        let confirm = payload
            .get("confirm")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if confirm {
            let base_version_id = required(&payload, "baseVersionId")?;
            if base.id != base_version_id {
                return Err(AppError::Conflict(
                    "resume changed after refinement preview; generate a new preview".into(),
                ));
            }
            let summary = required(&payload, "refinedSummary")?.trim().to_owned();
            let mut data = base.data.clone();
            data.summary = Some(summary);
            data.validate().map_err(resume_error)?;
            let tuned = save(ResumeVersion {
                id: id(),
                persona_id: base.persona_id,
                label: "Refined resume".into(),
                template: base.template,
                revision: 0,
                data,
                parent_id: Some(base.id),
                created_at: "local".into(),
            })?;
            return render_version(&tuned);
        }
        let current = MarkdownExporter
            .export(base.template, &base.data)
            .map_err(|e| AppError::Unavailable(format!("resume render failed: {e:?}")))?;
        let current = String::from_utf8(current).map_err(|_| AppError::Internal)?;
        let prompt=format!("以下是用户当前简历：\n\n{current}\n\n用户调优指令：{instruction}\n\n仅返回一段适合作为简历职业摘要的文本。不得新增、猜测或改变任何事实、数字、技能、公司、职位或时间；只能基于原文调整表达和侧重点。不要返回标题、解释或代码块。");
        let summary = generator(Some(persona_id), prompt, cancel)?;
        if summary.trim().is_empty() {
            return Err(AppError::Unavailable(
                "LLM returned an empty refinement".into(),
            ));
        }
        Ok(
            json!({"requiresConfirmation":true,"instruction":instruction,"baseVersionId":base.id,"refinedSummary":summary}),
        )
    })())
}

pub fn list_resume_versions(payload: Option<Value>) -> Envelope<Value> {
    outcome((|| {
        let payload = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let persona_id = required(&payload, "personaId")?;
        let c = connection()?;
        let repo = SqliteResumeVersionRepository::new(&c);
        let items = repo
            .list(persona_id)?
            .iter()
            .map(render_version)
            .collect::<Result<Vec<_>, _>>()?;
        let count = items.len();
        Ok(json!({"items":items,"count":count}))
    })())
}

pub fn diff_resume_versions(payload: Option<Value>) -> Envelope<Value> {
    outcome((|| {
        let payload = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let left = get_version(required(&payload, "leftVersionId")?)?
            .ok_or_else(|| AppError::NotFound("left resume version".into()))?;
        let right = get_version(required(&payload, "rightVersionId")?)?
            .ok_or_else(|| AppError::NotFound("right resume version".into()))?;
        if left.persona_id != right.persona_id {
            return Err(AppError::Validation(
                "resume versions must belong to the same persona".into(),
            ));
        }
        let d = diff(&left, &right);
        Ok(
            json!({"leftVersionId":left.id,"rightVersionId":right.id,"headerChanged":d.header_changed,"summaryChanged":d.summary_changed,"experienceAdded":d.experience_added,"experienceRemoved":d.experience_removed,"experienceChanged":d.experience_changed,"skillsAdded":d.skills_added,"skillsRemoved":d.skills_removed}),
        )
    })())
}

pub fn restore_resume_version(payload: Option<Value>) -> Envelope<Value> {
    outcome((|| {
        let payload = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let persona_id = required(&payload, "personaId")?;
        let source = get_version(required(&payload, "versionId")?)?
            .ok_or_else(|| AppError::NotFound("resume version".into()))?;
        if source.persona_id != persona_id {
            return Err(AppError::Validation(
                "resume version does not belong to persona".into(),
            ));
        }
        let parent = latest(&source.persona_id)?.map(|v| v.id);
        let restored = save(ResumeVersion {
            id: id(),
            persona_id: source.persona_id,
            label: format!("{} (restored)", source.label),
            template: source.template,
            revision: 0,
            data: source.data,
            parent_id: parent,
            created_at: "local".into(),
        })?;
        render_version(&restored)
    })())
}

pub fn export_resume_pdf(payload: Option<Value>) -> Envelope<Value> {
    outcome((|| {
        let payload = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let persona_id = required(&payload, "personaId")?;
        let version = latest(persona_id)?;
        let version = match version {
            Some(value) => value,
            None => ResumeVersion {
                id: id(),
                persona_id: persona_id.into(),
                label: "Export".into(),
                template: ResumeTemplate::Modern,
                revision: 1,
                data: build(persona_id)?,
                parent_id: None,
                created_at: "local".into(),
            },
        };
        let bytes = SystemFontPdfExporter
            .export(version.template, &version.data)
            .map_err(|error| AppError::Unavailable(format!("PDF export failed: {error:?}")))?;
        Ok(
            json!({"pdfBase64":base64(&bytes),"filename":format!("resume-{}.pdf",persona_id),"versionId":version.id}),
        )
    })())
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut output = String::with_capacity((bytes.len() + 2) / 3 * 4);
    for chunk in bytes.chunks(3) {
        let value = (chunk[0] as u32) << 16
            | (chunk.get(1).copied().unwrap_or(0) as u32) << 8
            | chunk.get(2).copied().unwrap_or(0) as u32;
        output.push(ALPHABET[((value >> 18) & 63) as usize] as char);
        output.push(ALPHABET[((value >> 12) & 63) as usize] as char);
        output.push(if chunk.len() > 1 {
            ALPHABET[((value >> 6) & 63) as usize] as char
        } else {
            '='
        });
        output.push(if chunk.len() > 2 {
            ALPHABET[(value & 63) as usize] as char
        } else {
            '='
        });
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    #[test]
    fn base64_is_rfc4648_compatible() {
        assert_eq!(base64(b"PDF"), "UERG");
        assert_eq!(base64(b"PDF!"), "UERGIQ==");
    }
    #[test]
    fn unknown_template_is_rejected() {
        let value = serde_json::to_value(generate_resume(Some(
            json!({"personaId":"p","template":"unknown"}),
        )))
        .unwrap();
        assert_eq!(value["success"], false);
    }
    #[test]
    fn v2_resume_commands_reject_missing_payload() {
        for result in [
            list_resume_versions(None),
            diff_resume_versions(None),
            restore_resume_version(None),
        ] {
            let value = serde_json::to_value(result).unwrap();
            assert_eq!(value["success"], false);
            assert_eq!(value["error"]["code"], "VALIDATION");
        }
    }
    #[test]
    fn v2_contract_registers_resume_version_commands() {
        let value: Value =
            serde_json::from_str(include_str!("../../../contracts/commands/v2/commands.json"))
                .unwrap();
        let names = value["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| row[0].as_str().unwrap())
            .collect::<Vec<_>>();
        for name in [
            "listResumeVersions",
            "diffResumeVersions",
            "restoreResumeVersion",
        ] {
            assert!(names.contains(&name));
        }
    }
    #[test]
    fn refinement_preview_confirm_and_stale_protocol() {
        let _guard = crate::interface::commands::tests::ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("refine.db");
        drop(crate::infra::db::Database::open_and_migrate(&path).unwrap());
        std::env::set_var("CAREERCRAFT_DB_PATH", &path);
        let c = Connection::open(&path).unwrap();
        c.pragma_update(None, "foreign_keys", "ON").unwrap();
        c.execute("INSERT INTO personas(id,user_id,name,is_default,capability_weights,target_job_profiles,max_experiences) VALUES('p','u','Persona',1,'{}','[]',5)",[]).unwrap();
        let repo = SqliteResumeVersionRepository::new(&c);
        repo.save(&ResumeVersion {
            id: "base".into(),
            persona_id: "p".into(),
            label: "Base".into(),
            template: ResumeTemplate::Modern,
            revision: 0,
            data: ResumeRenderData {
                header: ResumeHeader {
                    full_name: "Test User".into(),
                    ..Default::default()
                },
                ..Default::default()
            },
            parent_id: None,
            created_at: "now".into(),
        })
        .unwrap();
        drop(c);
        let calls = Cell::new(0);
        let cancel = crate::infra::llm::CancellationToken::default();
        let preview = serde_json::to_value(chat_refine_resume_with_generator(
            Some(json!({"personaId":"p","instruction":"more concise"})),
            &cancel,
            |_, _, _| {
                calls.set(calls.get() + 1);
                Ok("Confirmed preview text".into())
            },
        ))
        .unwrap();
        assert_eq!(preview["success"], true);
        assert_eq!(preview["data"]["requiresConfirmation"], true);
        assert_eq!(preview["data"]["refinedSummary"], "Confirmed preview text");
        assert_eq!(calls.get(), 1);
        let c = Connection::open(&path).unwrap();
        assert_eq!(
            SqliteResumeVersionRepository::new(&c)
                .list("p")
                .unwrap()
                .len(),
            1
        );
        drop(c);
        let committed=serde_json::to_value(chat_refine_resume_with_generator(Some(json!({"personaId":"p","instruction":"more concise","confirm":true,"baseVersionId":"base","refinedSummary":"Confirmed preview text"})),&cancel,|_,_,_|panic!("confirm must not call provider"))).unwrap();
        assert_eq!(committed["success"], true);
        let c = Connection::open(&path).unwrap();
        let repo = SqliteResumeVersionRepository::new(&c);
        assert_eq!(repo.list("p").unwrap().len(), 2);
        assert_eq!(
            repo.latest("p").unwrap().unwrap().data.summary.as_deref(),
            Some("Confirmed preview text")
        );
        drop(c);
        let stale=serde_json::to_value(chat_refine_resume_with_generator(Some(json!({"personaId":"p","instruction":"again","confirm":true,"baseVersionId":"base","refinedSummary":"stale text"})),&cancel,|_,_,_|panic!("stale confirm must not call provider"))).unwrap();
        assert_eq!(stale["success"], false);
        assert_eq!(stale["error"]["code"], "CONFLICT");
        let c = Connection::open(&path).unwrap();
        assert_eq!(
            SqliteResumeVersionRepository::new(&c)
                .list("p")
                .unwrap()
                .len(),
            2
        );
        drop(c);
        let undone = serde_json::to_value(chat_refine_resume_with_generator(
            Some(json!({"personaId":"p","instruction":"undo"})),
            &cancel,
            |_, _, _| panic!("undo must not call provider"),
        ))
        .unwrap();
        assert_eq!(undone["success"], true);
        let c = Connection::open(&path).unwrap();
        assert_eq!(
            SqliteResumeVersionRepository::new(&c)
                .list("p")
                .unwrap()
                .len(),
            3
        );
        drop(c);
        let invalid = serde_json::to_value(chat_refine_resume(None)).unwrap();
        assert_eq!(invalid["error"]["code"], "VALIDATION");
        std::env::remove_var("CAREERCRAFT_DB_PATH");
    }
    #[test]
    fn resume_commands_generate_list_diff_restore_and_export() {
        let _guard = crate::interface::commands::tests::ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("matrix.db");
        drop(crate::infra::db::Database::open_and_migrate(&path).unwrap());
        std::env::set_var("CAREERCRAFT_DB_PATH", &path);
        let c = Connection::open(&path).unwrap();
        c.execute("INSERT INTO personas(id,user_id,name,is_default,identity_statement,career_narrative,capability_weights,target_job_profiles,max_experiences) VALUES('p','u','Ada',1,'Engineer','Builder','{}','[]',5)",[]).unwrap();
        c.execute("INSERT INTO personas(id,user_id,name,is_default,capability_weights,target_job_profiles,max_experiences) VALUES('q','q','Other',0,'{}','[]',5)",[]).unwrap();
        c.execute("INSERT INTO experiences(id,user_id,type,title,raw_description,structured_achievements,skills_demonstrated,metrics,status,version,start_date,end_date) VALUES('e','u','work','Developer','Built systems','[\"Improved quality\"]','[\"Rust\"]','[]','confirmed',1,'2020-01-01','2024-01-01')",[]).unwrap();
        c.execute("INSERT INTO experiences(id,user_id,type,title,raw_description,structured_achievements,skills_demonstrated,metrics,status,version,start_date) VALUES('edu','u','education','BSc','','[]','[]','[]','confirmed',1,'2016-01-01')",[]).unwrap();
        drop(c);
        let first = serde_json::to_value(generate_resume(Some(
            json!({"personaId":"p","template":"classic"}),
        )))
        .unwrap();
        assert_eq!(first["success"], true, "{first:?}");
        let first_id = first["data"]["versionId"].as_str().unwrap().to_owned();
        let second = serde_json::to_value(generate_resume(Some(
            json!({"personaId":"p","template":"technical"}),
        )))
        .unwrap();
        assert_eq!(second["success"], true, "{second:?}");
        let second_id = second["data"]["versionId"].as_str().unwrap().to_owned();
        let list =
            serde_json::to_value(list_resume_versions(Some(json!({"personaId":"p"})))).unwrap();
        assert_eq!(list["data"]["count"], 2, "{list:?}");
        let compared = serde_json::to_value(diff_resume_versions(Some(
            json!({"leftVersionId":first_id,"rightVersionId":second_id}),
        )))
        .unwrap();
        assert_eq!(compared["success"], true, "{compared:?}");
        let restored = serde_json::to_value(restore_resume_version(Some(
            json!({"personaId":"p","versionId":first["data"]["versionId"]}),
        )))
        .unwrap();
        assert_eq!(restored["success"], true, "{restored:?}");
        let exported =
            serde_json::to_value(export_resume_pdf(Some(json!({"personaId":"p"})))).unwrap();
        assert_eq!(exported["success"], true);
        assert!(exported["data"]["pdfBase64"]
            .as_str()
            .unwrap()
            .starts_with("JVBER"));
        let fallback =
            serde_json::to_value(export_resume_pdf(Some(json!({"personaId":"q"})))).unwrap();
        assert_eq!(fallback["success"], true);
        let c = Connection::open(&path).unwrap();
        let q = SqliteResumeVersionRepository::new(&c)
            .save(&ResumeVersion {
                id: "qv".into(),
                persona_id: "q".into(),
                label: "q".into(),
                template: ResumeTemplate::Modern,
                revision: 0,
                data: ResumeRenderData {
                    header: ResumeHeader {
                        full_name: "Other".into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                parent_id: None,
                created_at: "now".into(),
            })
            .unwrap();
        drop(c);
        let cross = serde_json::to_value(diff_resume_versions(Some(
            json!({"leftVersionId":first["data"]["versionId"],"rightVersionId":q.id}),
        )))
        .unwrap();
        assert_eq!(cross["error"]["code"], "VALIDATION");
        let wrong = serde_json::to_value(restore_resume_version(Some(
            json!({"personaId":"q","versionId":first["data"]["versionId"]}),
        )))
        .unwrap();
        assert_eq!(wrong["error"]["code"], "VALIDATION");
        let missing = serde_json::to_value(diff_resume_versions(Some(
            json!({"leftVersionId":"missing","rightVersionId":"also"}),
        )))
        .unwrap();
        assert_eq!(missing["error"]["code"], "NOT_FOUND");
        std::env::remove_var("CAREERCRAFT_DB_PATH");
    }
    #[test]
    fn refinement_rejects_blank_provider_output_and_incomplete_confirmation() {
        let _guard = crate::interface::commands::tests::ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("errors.db");
        drop(crate::infra::db::Database::open_and_migrate(&path).unwrap());
        std::env::set_var("CAREERCRAFT_DB_PATH", &path);
        let c = Connection::open(&path).unwrap();
        c.execute("INSERT INTO personas(id,user_id,name,is_default,capability_weights,target_job_profiles,max_experiences) VALUES('p','u','Ada',1,'{}','[]',5)",[]).unwrap();
        SqliteResumeVersionRepository::new(&c)
            .save(&ResumeVersion {
                id: "base".into(),
                persona_id: "p".into(),
                label: "base".into(),
                template: ResumeTemplate::Modern,
                revision: 0,
                data: ResumeRenderData {
                    header: ResumeHeader {
                        full_name: "Ada".into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                parent_id: None,
                created_at: "now".into(),
            })
            .unwrap();
        drop(c);
        let cancel = crate::infra::llm::CancellationToken::default();
        let blank = serde_json::to_value(chat_refine_resume_with_generator(
            Some(json!({"personaId":"p","instruction":"x"})),
            &cancel,
            |_, _, _| Ok(" ".into()),
        ))
        .unwrap();
        assert_eq!(blank["error"]["code"], "UNAVAILABLE");
        let missing = serde_json::to_value(chat_refine_resume_with_generator(
            Some(json!({"personaId":"p","instruction":"x","confirm":true})),
            &cancel,
            |_, _, _| panic!(),
        ))
        .unwrap();
        assert_eq!(missing["error"]["code"], "VALIDATION");
        std::env::remove_var("CAREERCRAFT_DB_PATH");
    }
}
