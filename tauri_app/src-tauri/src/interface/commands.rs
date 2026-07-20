//! Versioned command facade. Commands perform work or return a specific domain/configuration error.
use crate::{
    application::{
        experiences, fit_scores, personas,
        ports::{ExperienceRepository, PersonaRepository, SecretStore},
    },
    domain::entities::*,
    error::{AppError, Envelope, ErrorCode},
    infra::{
        repositories::{SqliteExperienceRepository, SqlitePersonaRepository},
        secrets::WindowsCredentialStore,
    },
};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant},
};

static OPEN_TOKENS: OnceLock<Mutex<HashMap<String, (String, Instant)>>> = OnceLock::new();
fn issue_open_token(url: &str) -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    let token = format!(
        "open-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    );
    let mut tokens = OPEN_TOKENS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .expect("open token registry poisoned");
    tokens.retain(|_, (_, at)| at.elapsed() < Duration::from_secs(120));
    tokens.insert(token.clone(), (url.into(), Instant::now()));
    token
}
fn consume_open_token(token: &str) -> Result<String, AppError> {
    let mut tokens = OPEN_TOKENS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .map_err(|_| AppError::Internal)?;
    let (url, at) = tokens
        .remove(token)
        .ok_or_else(|| AppError::Validation("open token is invalid or already used".into()))?;
    if at.elapsed() > Duration::from_secs(120) {
        return Err(AppError::Validation("open token expired".into()));
    }
    Ok(url)
}

#[path = "resume_commands.rs"]
pub(crate) mod resume_commands;
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn generate_resume(payload: Option<Value>) -> Envelope<Value> {
    resume_commands::generate_resume(payload)
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn export_resume_pdf(payload: Option<Value>) -> Envelope<Value> {
    resume_commands::export_resume_pdf(payload)
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn chat_refine_resume(payload: Option<Value>) -> Envelope<Value> {
    resume_commands::chat_refine_resume(payload)
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn list_resume_versions(payload: Option<Value>) -> Envelope<Value> {
    resume_commands::list_resume_versions(payload)
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn diff_resume_versions(payload: Option<Value>) -> Envelope<Value> {
    resume_commands::diff_resume_versions(payload)
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn restore_resume_version(payload: Option<Value>) -> Envelope<Value> {
    resume_commands::restore_resume_version(payload)
}

pub const CONTRACT_COMMANDS: [&str; 33] = [
    "getExperiences",
    "saveExperience",
    "deleteExperience",
    "getPersonas",
    "getPersonaById",
    "createPersona",
    "updatePersona",
    "deletePersona",
    "getExperiencesWithFitScore",
    "updateFitScore",
    "generateResume",
    "exportResumePDF",
    "chatRefineResume",
    "getSettings",
    "saveSettings",
    "testLLMConnection",
    "importExperiences",
    "importFile",
    "parseJD",
    "matchJob",
    "listJobs",
    "deleteJob",
    "getJobMatches",
    "updateMatchStatus",
    "reframeResume",
    "getReframeResults",
    "updateReframe",
    "resetReframe",
    "getLearningPath",
    "getLearningPathsBySource",
    "getSkillGraph",
    "getSkillResources",
    "searchSkills",
];

fn stable_id(prefix: &str, parts: &[&str]) -> String {
    use std::{
        collections::hash_map::DefaultHasher,
        hash::{Hash, Hasher},
    };
    let mut h = DefaultHasher::new();
    parts.hash(&mut h);
    format!("{prefix}-{:016x}", h.finish())
}

fn connection() -> Result<Connection, AppError> {
    crate::infra::db::open_runtime_connection()
}
fn reconcile_credential_target<S: SecretStore>(
    store: &S,
    old: Option<&str>,
    new: &str,
    key: Option<&str>,
) -> Result<(), AppError> {
    if old.is_some_and(|v| v != new)
        && key.is_none()
        && store.exists(old.unwrap()).map_err(AppError::from)?
    {
        return Err(AppError::Validation(
            "credentialTarget changed; apiKey must be entered again".into(),
        ));
    }
    if let Some(key) = key {
        store.put(new, key).map_err(AppError::from)?;
        if let Some(old) = old.filter(|v| *v != new) {
            store.delete(old).map_err(AppError::from)?;
        }
    }
    Ok(())
}
fn credential_target(provider: &str, endpoint: &str) -> String {
    let mut hash = 0xcbf29ce484222325u64;
    for byte in endpoint.trim_end_matches('/').to_ascii_lowercase().bytes() {
        hash ^= byte as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!(
        "provider/{}/endpoint/{hash:016x}",
        provider.trim().to_ascii_lowercase()
    )
}
fn llm_generate(c: &Connection, prompt: String) -> Result<String, AppError> {
    use crate::{
        application::llm_orchestration::{
            generate_with_fallback, EventSink, RetryPolicy, RetrySleeper,
        },
        domain::llm::{GenerationRequest, LlmMessage, LlmRole, ModelRef, StreamEvent},
        infra::llm::{CancellationToken, OpenAiCompatibleProvider, ProviderConfig},
    };
    let mut s=c.prepare("SELECT name,base_url,default_model,credential_target FROM provider_configs WHERE enabled=1 ORDER BY name")?;
    let configs = s
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    if configs.is_empty() {
        return Err(AppError::Validation(
            "no enabled LLM provider configured".into(),
        ));
    }
    let store = WindowsCredentialStore;
    let mut providers = Vec::new();
    let mut routes = Vec::new();
    for (name, url, model, target) in configs {
        let key = store.get(&target).map_err(AppError::from)?;
        providers.push(
            OpenAiCompatibleProvider::new(
                ProviderConfig {
                    provider: name.clone(),
                    base_url: url,
                    default_model: model.clone(),
                    credential_target: target,
                    enabled: true,
                },
                key,
            )
            .map_err(|e| AppError::Validation(e.message))?,
        );
        routes.push(ModelRef {
            provider: name,
            model,
        });
    }
    let refs = providers
        .iter()
        .map(|p| p as &dyn crate::application::llm_orchestration::LlmProvider)
        .collect::<Vec<_>>();
    struct Sleep;
    impl RetrySleeper for Sleep {
        fn sleep_ms(&self, n: u64) {
            std::thread::sleep(std::time::Duration::from_millis(n))
        }
    }
    struct Sink;
    impl EventSink for Sink {
        fn emit(&mut self, _: StreamEvent) {}
    }
    let request = GenerationRequest {
        messages: vec![LlmMessage {
            role: LlmRole::User,
            content: prompt,
        }],
        preferred: None,
        temperature: 0.2,
        max_output_tokens: 1200,
    };
    generate_with_fallback(
        &refs,
        &routes,
        &request,
        &RetryPolicy::default(),
        &Sleep,
        &CancellationToken::default(),
        &mut Sink,
    )
    .map(|r| r.text)
    .map_err(|e| AppError::Unavailable(e.message))
}
pub(crate) fn generate_for_persona(
    persona_id: Option<&str>,
    prompt: String,
    cancel: &crate::infra::llm::CancellationToken,
) -> Result<String, AppError> {
    use crate::{
        application::llm_orchestration::{
            generate_with_fallback, EventSink, RetryPolicy, RetrySleeper,
        },
        domain::llm::{GenerationRequest, LlmMessage, LlmRole, ModelRef, StreamEvent},
        infra::llm::{OpenAiCompatibleProvider, ProviderConfig},
    };
    let c = connection()?;
    let preferred = persona_id.and_then(|id| {
        c.query_row(
            "SELECT preferred_model FROM personas WHERE id=?1",
            [id],
            |r| r.get::<_, Option<String>>(0),
        )
        .ok()
        .flatten()
    });
    let mut s=c.prepare("SELECT name,base_url,default_model,credential_target FROM provider_configs WHERE enabled=1 ORDER BY name")?;
    let mut configs = s
        .query_map([], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
            ))
        })?
        .collect::<Result<Vec<_>, _>>()?;
    if configs.is_empty() {
        return Err(AppError::Validation(
            "no enabled LLM provider configured".into(),
        ));
    }
    if let Some(pref) = &preferred {
        configs.sort_by_key(|(name, _, model, _)| {
            if pref == model || pref == &format!("{name}/{model}") || pref == name {
                0
            } else {
                1
            }
        });
    }
    let store = WindowsCredentialStore;
    let mut providers = Vec::new();
    let mut routes = Vec::new();
    for (name, url, model, target) in configs {
        let key = store.get(&target).map_err(AppError::from)?;
        providers.push(
            OpenAiCompatibleProvider::new(
                ProviderConfig {
                    provider: name.clone(),
                    base_url: url,
                    default_model: model.clone(),
                    credential_target: target,
                    enabled: true,
                },
                key,
            )
            .map_err(|e| AppError::Validation(e.message))?,
        );
        routes.push(ModelRef {
            provider: name,
            model,
        });
    }
    let refs = providers
        .iter()
        .map(|p| p as &dyn crate::application::llm_orchestration::LlmProvider)
        .collect::<Vec<_>>();
    struct Sleep;
    impl RetrySleeper for Sleep {
        fn sleep_ms(&self, n: u64) {
            std::thread::sleep(std::time::Duration::from_millis(n))
        }
    }
    struct Sink;
    impl EventSink for Sink {
        fn emit(&mut self, _: StreamEvent) {}
    }
    let request = GenerationRequest {
        messages: vec![LlmMessage {
            role: LlmRole::User,
            content: prompt,
        }],
        preferred: None,
        temperature: 0.2,
        max_output_tokens: 1200,
    };
    generate_with_fallback(
        &refs,
        &routes,
        &request,
        &RetryPolicy::default(),
        &Sleep,
        cancel,
        &mut Sink,
    )
    .map(|r| r.text)
    .map_err(|e| AppError::Unavailable(e.message))
}
fn required<'a>(v: &'a Value, key: &str) -> Result<&'a str, AppError> {
    v.get(key)
        .and_then(Value::as_str)
        .filter(|v| !v.trim().is_empty())
        .ok_or_else(|| AppError::Validation(format!("{key} is required")))
}
fn result<T: serde::Serialize>(v: Result<T, AppError>) -> Envelope<Value> {
    match v {
        Ok(x) => Envelope::ok(serde_json::to_value(x).unwrap_or(Value::Null)),
        Err(e) => Envelope::from(Err::<Value, _>(e)),
    }
}
fn exp_json(e: &Experience) -> Value {
    json!({"id":e.id,"userId":e.user_id,"type":match e.kind{ExperienceType::Work=>"work",ExperienceType::Project=>"project",ExperienceType::Education=>"education",ExperienceType::Certification=>"certification"},"title":e.title,"organization":e.organization,"startDate":e.start_date,"endDate":e.end_date,"rawDescription":e.raw_description,"structuredAchievements":e.structured_achievements,"skillsDemonstrated":e.skills_demonstrated,"status":match e.status{ExperienceStatus::Draft=>"draft",ExperienceStatus::Confirmed=>"confirmed",ExperienceStatus::Discarded=>"discarded",ExperienceStatus::Archived=>"archived"},"version":e.version})
}
fn persona_json(p: Persona) -> Value {
    json!({"id":p.id,"userId":p.user_id,"name":p.name,"isDefault":p.is_default,"identityStatement":p.identity_statement,"careerNarrative":p.career_narrative,"toneStyle":p.tone_style,"capabilityWeights":p.capability_weights.into_iter().collect::<std::collections::BTreeMap<_,_>>(),"targetJobProfiles":p.target_job_profiles,"maxExperiences":p.max_experiences,"preferredModel":p.preferred_model})
}
fn exp_type(v: &str) -> Result<ExperienceType, AppError> {
    match v {
        "work" => Ok(ExperienceType::Work),
        "project" => Ok(ExperienceType::Project),
        "education" => Ok(ExperienceType::Education),
        "certification" => Ok(ExperienceType::Certification),
        _ => Err(AppError::Validation("invalid experience type".into())),
    }
}
fn exp_status(v: &str) -> Result<ExperienceStatus, AppError> {
    match v {
        "draft" => Ok(ExperienceStatus::Draft),
        "confirmed" => Ok(ExperienceStatus::Confirmed),
        "discarded" => Ok(ExperienceStatus::Discarded),
        "archived" => Ok(ExperienceStatus::Archived),
        _ => Err(AppError::Validation("invalid experience status".into())),
    }
}
fn str_vec(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub fn get_experiences(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let c = connection()?;
        let r = SqliteExperienceRepository::new(&c);
        Ok(Value::Array(
            r.list(
                payload
                    .as_ref()
                    .and_then(|v| v.get("userId"))
                    .and_then(Value::as_str)
                    .unwrap_or("default"),
            )?
            .iter()
            .map(exp_json)
            .collect(),
        ))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn save_experience(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let c = connection()?;
        let r = SqliteExperienceRepository::new(&c);
        if let Some(id) = v.get("id").and_then(Value::as_str) {
            let patch = ExperiencePatch {
                title: v.get("title").and_then(Value::as_str).map(str::to_owned),
                organization: v.get("organization").map(|x| x.as_str().map(str::to_owned)),
                start_date: v.get("startDate").map(|x| x.as_str().map(str::to_owned)),
                end_date: v.get("endDate").map(|x| x.as_str().map(str::to_owned)),
                status: v
                    .get("status")
                    .and_then(Value::as_str)
                    .map(exp_status)
                    .transpose()?,
            };
            let e = experiences::update(
                &r,
                id,
                v.get("version")
                    .and_then(Value::as_u64)
                    .ok_or_else(|| AppError::Validation("version is required".into()))?
                    as u32,
                &patch,
            )
            .map_err(AppError::from)?;
            Ok(exp_json(&e))
        } else {
            let e = Experience {
                id: required(&v, "newId")?.into(),
                user_id: v
                    .get("userId")
                    .and_then(Value::as_str)
                    .unwrap_or("default")
                    .into(),
                kind: exp_type(required(&v, "type")?)?,
                title: required(&v, "title")?.into(),
                organization: v
                    .get("organization")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                start_date: v
                    .get("startDate")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                end_date: v.get("endDate").and_then(Value::as_str).map(str::to_owned),
                raw_description: v
                    .get("rawDescription")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .into(),
                structured_achievements: str_vec(v.get("structuredAchievements")),
                skills_demonstrated: str_vec(v.get("skillsDemonstrated")),
                status: v
                    .get("status")
                    .and_then(Value::as_str)
                    .map(exp_status)
                    .transpose()?
                    .unwrap_or(ExperienceStatus::Draft),
                version: 1,
            };
            experiences::create(&r, &e).map_err(AppError::from)?;
            Ok(exp_json(&e))
        }
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn delete_experience(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let id = required(&v, "experienceId")?;
        let c = connection()?;
        let r = SqliteExperienceRepository::new(&c);
        let version = v
            .get("version")
            .and_then(Value::as_u64)
            .ok_or_else(|| AppError::Validation("version is required".into()))?
            as u32;
        r.delete(id, version).map_err(AppError::from)?;
        Ok(json!({"deleted":true}))
    })())
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub fn get_personas(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let c = connection()?;
        let r = SqlitePersonaRepository::new(&c);
        Ok(Value::Array(
            r.list(
                payload
                    .as_ref()
                    .and_then(|v| v.get("userId"))
                    .and_then(Value::as_str)
                    .unwrap_or("default"),
            )?
            .into_iter()
            .map(persona_json)
            .collect(),
        ))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn get_persona_by_id(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let c = connection()?;
        let r = SqlitePersonaRepository::new(&c);
        r.get(required(&v, "personaId")?)?
            .map(persona_json)
            .ok_or_else(|| AppError::NotFound("persona".into()))
    })())
}
fn persona_from(v: &Value) -> Result<Persona, AppError> {
    let weights = v
        .get("capabilityWeights")
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter_map(|(k, v)| v.as_f64().map(|n| (k.clone(), n)))
                .collect()
        })
        .unwrap_or_default();
    Ok(Persona {
        id: required(v, "id")?.into(),
        user_id: v
            .get("userId")
            .and_then(Value::as_str)
            .unwrap_or("default")
            .into(),
        name: required(v, "name")?.into(),
        is_default: v.get("isDefault").and_then(Value::as_bool).unwrap_or(false),
        identity_statement: v
            .get("identityStatement")
            .and_then(Value::as_str)
            .map(str::to_owned),
        career_narrative: v
            .get("careerNarrative")
            .and_then(Value::as_str)
            .map(str::to_owned),
        tone_style: v
            .get("toneStyle")
            .and_then(Value::as_str)
            .map(str::to_owned),
        capability_weights: weights,
        target_job_profiles: str_vec(v.get("targetJobProfiles")),
        max_experiences: v.get("maxExperiences").and_then(Value::as_u64).unwrap_or(5) as u32,
        preferred_model: v
            .get("preferredModel")
            .and_then(Value::as_str)
            .map(str::to_owned),
    })
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn create_persona(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let p = persona_from(
            &payload.ok_or_else(|| AppError::Validation("payload is required".into()))?,
        )?;
        let c = connection()?;
        let r = SqlitePersonaRepository::new(&c);
        personas::create(&r, &p).map_err(AppError::from)?;
        Ok(persona_json(p))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn update_persona(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let id = required(&v, "personaId")?;
        let data = v.get("data").unwrap_or(&v);
        let weights = data
            .get("capabilityWeights")
            .and_then(Value::as_object)
            .map(|m| {
                m.iter()
                    .filter_map(|(k, v)| v.as_f64().map(|n| (k.clone(), n)))
                    .collect()
            });
        let p = PersonaPatch {
            name: data.get("name").and_then(Value::as_str).map(str::to_owned),
            identity_statement: data
                .get("identityStatement")
                .map(|x| x.as_str().map(str::to_owned)),
            career_narrative: data
                .get("careerNarrative")
                .map(|x| x.as_str().map(str::to_owned)),
            tone_style: data.get("toneStyle").map(|x| x.as_str().map(str::to_owned)),
            capability_weights: weights,
            target_job_profiles: data.get("targetJobProfiles").map(|x| str_vec(Some(x))),
            max_experiences: data
                .get("maxExperiences")
                .and_then(Value::as_u64)
                .map(|x| x as u32),
            preferred_model: data
                .get("preferredModel")
                .map(|x| x.as_str().map(str::to_owned)),
        };
        let c = connection()?;
        let r = SqlitePersonaRepository::new(&c);
        Ok(persona_json(
            personas::update(&r, id, &p).map_err(AppError::from)?,
        ))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn delete_persona(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let c = connection()?;
        SqlitePersonaRepository::new(&c)
            .delete(required(&v, "personaId")?)
            .map_err(AppError::from)?;
        Ok(json!({"deleted":true}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn get_experiences_with_fit_score(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let id = required(&v, "personaId")?;
        let c = connection()?;
        let er = SqliteExperienceRepository::new(&c);
        let pr = SqlitePersonaRepository::new(&c);
        let rows = fit_scores::recalculate(&er, &pr, id).map_err(AppError::from)?;
        Ok(json!(rows.into_iter().map(|w|json!({"experienceId":w.experience_id,"relevanceScore":w.relevance_score*100.0,"userOverridden":w.user_overridden})).collect::<Vec<_>>()))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn update_fit_score(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let c = connection()?;
        let pr = SqlitePersonaRepository::new(&c);
        let score = v
            .get("score")
            .and_then(Value::as_f64)
            .ok_or_else(|| AppError::Validation("score is required".into()))?
            / 100.0;
        let w = fit_scores::override_score(
            &pr,
            required(&v, "personaId")?,
            required(&v, "experienceId")?,
            score,
        )
        .map_err(AppError::from)?;
        Ok(
            json!({"experienceId":w.experience_id,"relevanceScore":w.relevance_score*100.0,"userOverridden":true}),
        )
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn import_experiences(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let format = required(&v, "format")?;
        let content = required(&v, "content")?;
        let values = if format == "json" {
            serde_json::from_str::<Vec<Value>>(content)
                .map_err(|e| AppError::Validation(format!("invalid JSON: {e}")))?
        } else {
            vec![
                json!({"title":content.lines().find(|x|!x.trim().is_empty()).unwrap_or("导入经历"),"rawDescription":content,"type":"work"}),
            ]
        };
        let mut rows = Vec::new();
        for (i, x) in values.iter().enumerate() {
            let raw = x
                .get("rawDescription")
                .or_else(|| x.get("raw_description"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let title = x
                .get("title")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .ok_or_else(|| AppError::Validation(format!("row {i}: title is required")))?;
            rows.push(Experience {
                id: stable_id("e", &[title, raw, &i.to_string()]),
                user_id: "default".into(),
                kind: exp_type(x.get("type").and_then(Value::as_str).unwrap_or("work"))?,
                title: title.into(),
                organization: x
                    .get("organization")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                start_date: x
                    .get("startDate")
                    .and_then(Value::as_str)
                    .map(str::to_owned),
                end_date: x.get("endDate").and_then(Value::as_str).map(str::to_owned),
                raw_description: raw.into(),
                structured_achievements: str_vec(x.get("structuredAchievements")),
                skills_demonstrated: str_vec(x.get("skillsDemonstrated")),
                status: ExperienceStatus::Confirmed,
                version: 1,
            });
        }
        let c = connection()?;
        let r = SqliteExperienceRepository::new(&c);
        let count = experiences::import_batch(&r, &rows).map_err(AppError::from)?;
        Ok(json!({"count":count}))
    })())
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub fn import_file(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        use base64::Engine;
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let name = required(&v, "fileName")?;
        let encoded = required(&v, "base64Content")?;
        const MAX_ENCODED: usize = ((20 * 1024 * 1024 + 2) / 3) * 4;
        if encoded.len() > MAX_ENCODED {
            return Err(AppError::Validation("file exceeds 20 MiB".into()));
        }
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|_| AppError::Validation("base64Content is invalid".into()))?;
        let text = crate::infra::documents::import::extract(name, &bytes).map_err(|e| match e {
            crate::infra::documents::import::ImportError::Invalid(x) => AppError::Validation(x),
            crate::infra::documents::import::ImportError::Unsupported(x) => {
                AppError::Unavailable(x)
            }
            crate::infra::documents::import::ImportError::Corrupt(x) => AppError::Validation(x),
        })?;
        let imported = import_experiences(Some(
            json!({"format":if name.ends_with(".json"){"json"}else{"text"},"content":text}),
        ));
        match imported {
            Envelope::Ok { data, .. } => Ok(data),
            Envelope::Error { error, .. } => Err(AppError::Validation(error.message)),
        }
    })())
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub fn get_settings(_payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let c = connection()?;
        let mut s=c.prepare("SELECT name,base_url,default_model,credential_target,enabled FROM provider_configs ORDER BY name")?;
        let rows = s
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, String>(2)?,
                    r.get::<_, String>(3)?,
                    r.get::<_, bool>(4)?,
                ))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        let store = WindowsCredentialStore;
        let rows = rows
            .into_iter()
            .map(|(name,base_url,default_model,target,enabled)| {
                json!({"name":name,"baseUrl":base_url,"defaultModel":default_model,"enabled":enabled,"hasKey":store.exists(&target).unwrap_or(false)})
            })
            .collect::<Vec<_>>();
        Ok(json!({"providers":rows}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn save_settings(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let providers = v
            .get("providers")
            .and_then(Value::as_array)
            .ok_or_else(|| AppError::Validation("providers array is required".into()))?;
        let c = connection()?;
        let store = WindowsCredentialStore;
        for p in providers {
            let name = required(p, "name")?;
            let base_url = required(p, "baseUrl")?;
            let target = credential_target(name, base_url);
            let config = crate::infra::llm::ProviderConfig {
                provider: name.into(),
                base_url: base_url.into(),
                default_model: required(p, "defaultModel")?.into(),
                credential_target: target,
                enabled: p.get("enabled").and_then(Value::as_bool).unwrap_or(true),
            };
            config
                .validate()
                .map_err(|e| AppError::Validation(e.into()))?;
            let old = c
                .query_row(
                    "SELECT base_url,credential_target FROM provider_configs WHERE name=?1",
                    [name],
                    |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)),
                )
                .optional()?;
            let key = p
                .get("apiKey")
                .and_then(Value::as_str)
                .filter(|x| !x.is_empty());
            if old
                .as_ref()
                .is_some_and(|(url, _)| url.trim_end_matches('/') != base_url.trim_end_matches('/'))
                && key.is_none()
            {
                return Err(AppError::Validation(
                    "endpoint changed; apiKey must be entered again".into(),
                ));
            }
            reconcile_credential_target(
                &store,
                old.as_ref().map(|(_, target)| target.as_str()),
                &config.credential_target,
                key,
            )?;
            c.execute("INSERT INTO provider_configs(name,base_url,default_model,credential_target,enabled) VALUES(?1,?2,?3,?4,?5) ON CONFLICT(name) DO UPDATE SET base_url=excluded.base_url,default_model=excluded.default_model,credential_target=excluded.credential_target,enabled=excluded.enabled,updated_at=CURRENT_TIMESTAMP",rusqlite::params![config.provider,config.base_url,config.default_model,config.credential_target,config.enabled])?;
        }
        Ok(json!({"saved":providers.len()}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn test_llm_connection(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.unwrap_or_else(|| json!({}));
        let c = connection()?;
        let name = v.get("name").and_then(Value::as_str);
        let (provider, url, model, target): (String, String, String, String) = if let Some(name) =
            name
        {
            c.query_row("SELECT name,base_url,default_model,credential_target FROM provider_configs WHERE name=?1 AND enabled=1",[name],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(|e|if matches!(e,rusqlite::Error::QueryReturnedNoRows){AppError::NotFound("provider".into())}else{e.into()})?
        } else {
            c.query_row("SELECT name,base_url,default_model,credential_target FROM provider_configs WHERE enabled=1 ORDER BY name LIMIT 1",[],|r|Ok((r.get(0)?,r.get(1)?,r.get(2)?,r.get(3)?))).map_err(|e|if matches!(e,rusqlite::Error::QueryReturnedNoRows){AppError::Validation("no enabled provider configured".into())}else{e.into()})?
        };
        let key = WindowsCredentialStore
            .get(&target)
            .map_err(AppError::from)?;
        let cfg = crate::infra::llm::ProviderConfig {
            provider: provider.clone(),
            base_url: url,
            default_model: model,
            credential_target: target,
            enabled: true,
        };
        crate::infra::llm::OpenAiCompatibleProvider::new(cfg, key)
            .map_err(|e| AppError::Validation(e.message))?
            .probe()
            .map_err(|e| AppError::Unavailable(e.message))?;
        Ok(json!({"connected":true,"provider":provider}))
    })())
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub fn parse_jd(jd_text: String) -> Envelope<Value> {
    match crate::application::jobs::parse_jd_locally(&jd_text) {
        Ok(v) => {
            let id = stable_id("j", &[&v.raw_text]);
            let saved=connection().and_then(|c|c.execute("INSERT INTO job_descs(id,raw_text,title,years_of_experience,parsed_skills,source) VALUES(?1,?2,?3,?4,?5,'manual') ON CONFLICT(id) DO NOTHING",rusqlite::params![id,v.raw_text,v.title,v.minimum_years.map(|n|n.to_string()),serde_json::to_string(&v.required_skills).unwrap_or_else(|_|"[]".into())]).map(|_|()).map_err(AppError::from));
            match saved {
                Ok(()) => Envelope::ok(
                    json!({"id":id,"title":v.title,"requiredSkills":v.required_skills,"minimumYears":v.minimum_years,"rawText":v.raw_text}),
                ),
                Err(e) => Envelope::from(Err::<Value, _>(e)),
            }
        }
        Err(_) => Envelope::error(ErrorCode::Validation, "jdText must not be blank"),
    }
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn collect_job_url(payload: Option<Value>) -> Envelope<Value> {
    let url = match payload
        .as_ref()
        .and_then(|v| v.get("url"))
        .and_then(Value::as_str)
    {
        Some(v) => v,
        None => {
            return Envelope::from(Err::<Value, _>(AppError::Validation(
                "url is required".into(),
            )))
        }
    };
    if crate::infra::http::UrlCollectionRequest::new(url).is_err() {
        return Envelope::ok(json!({"manualFallbackRequired":true,"reason":"UnsafeOrInvalidUrl"}));
    }
    let open_token = issue_open_token(url);
    match crate::infra::http::collect(url) {
        crate::infra::http::CollectionOutcome::Collected { final_url, text } => Envelope::ok(
            json!({"manualFallbackRequired":false,"finalUrl":final_url,"text":text,"openToken":open_token}),
        ),
        crate::infra::http::CollectionOutcome::ManualInputRequired { reason, .. } => Envelope::ok(
            json!({"manualFallbackRequired":true,"reason":format!("{reason:?}"),"openToken":open_token}),
        ),
    }
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub fn list_jobs(_payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let c = connection()?;
        let mut s=c.prepare("SELECT id,raw_text,title,company,years_of_experience,parsed_skills,source FROM job_descs ORDER BY created_at DESC")?;
        let rows=s.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"rawText":r.get::<_,String>(1)?,"title":r.get::<_,Option<String>>(2)?,"company":r.get::<_,Option<String>>(3)?,"yearsOfExperience":r.get::<_,Option<String>>(4)?,"parsedSkills":serde_json::from_str::<Value>(&r.get::<_,Option<String>>(5)?.unwrap_or_else(||"[]".into())).unwrap_or(json!([])),"source":r.get::<_,Option<String>>(6)?})))?.collect::<Result<Vec<_>,_>>()?;
        Ok(json!(rows))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn delete_job(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let c = connection()?;
        if c.execute(
            "DELETE FROM job_descs WHERE id=?1",
            [required(&v, "jobDescId")?],
        )? == 0
        {
            return Err(AppError::NotFound("job".into()));
        }
        Ok(json!({"deleted":true}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn match_job(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        use crate::domain::jobs::{score_match, CandidateEvidence, ParsedJob};
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let jid = required(&v, "jobDescId")?;
        let pid = required(&v, "personaId")?;
        let c = connection()?;
        let (skills,years):(String,Option<String>)=c.query_row("SELECT COALESCE(parsed_skills,'[]'),years_of_experience FROM job_descs WHERE id=?1",[jid],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|e|if matches!(e,rusqlite::Error::QueryReturnedNoRows){AppError::NotFound("job".into())}else{e.into()})?;
        let persona = SqlitePersonaRepository::new(&c)
            .get(pid)?
            .ok_or_else(|| AppError::NotFound("persona".into()))?;
        let job = ParsedJob {
            required_skills: serde_json::from_str(&skills).unwrap_or_default(),
            minimum_years: years.and_then(|x| x.parse().ok()),
            ..Default::default()
        };
        let candidate = CandidateEvidence {
            skills: persona
                .capability_weights
                .into_iter()
                .map(|x| x.0)
                .collect(),
            years_experience: 0.0,
            industry_terms: vec![],
            education_terms: vec![],
        };
        let m = score_match(&job, &candidate);
        let id = stable_id("m", &[jid, pid]);
        let breakdown = json!({"skills":m.skill_score,"experience":m.experience_score,"industry":m.industry_score,"education":m.education_score});
        c.execute("INSERT INTO job_matches(id,persona_id,job_desc_id,match_score,matched_skills,missing_skills,score_breakdown,tracking_status) VALUES(?1,?2,?3,?4,?5,?6,?7,'new') ON CONFLICT(id) DO UPDATE SET match_score=excluded.match_score,matched_skills=excluded.matched_skills,missing_skills=excluded.missing_skills,score_breakdown=excluded.score_breakdown,updated_at=CURRENT_TIMESTAMP",rusqlite::params![id,pid,jid,m.total,serde_json::to_string(&m.matched_skills).unwrap(),serde_json::to_string(&m.missing_skills).unwrap(),breakdown.to_string()])?;
        Ok(
            json!({"id":id,"matchScore":m.total,"matchedSkills":m.matched_skills,"missingSkills":m.missing_skills,"scoreBreakdown":breakdown}),
        )
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn get_job_matches(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let c = connection()?;
        let mut s=c.prepare("SELECT id,persona_id,job_desc_id,match_score,matched_skills,missing_skills,score_breakdown,tracking_status FROM job_matches WHERE job_desc_id=?1 ORDER BY match_score DESC")?;
        let rows=s.query_map([required(&v,"jobDescId")?],|r|Ok(json!({"id":r.get::<_,String>(0)?,"personaId":r.get::<_,String>(1)?,"jobDescId":r.get::<_,String>(2)?,"matchScore":r.get::<_,u8>(3)?,"matchedSkills":serde_json::from_str::<Value>(&r.get::<_,Option<String>>(4)?.unwrap_or_else(||"[]".into())).unwrap_or(json!([])),"missingSkills":serde_json::from_str::<Value>(&r.get::<_,Option<String>>(5)?.unwrap_or_else(||"[]".into())).unwrap_or(json!([])),"scoreBreakdown":serde_json::from_str::<Value>(&r.get::<_,Option<String>>(6)?.unwrap_or_else(||"{}".into())).unwrap_or(json!({})),"trackingStatus":r.get::<_,String>(7)?})))?.collect::<Result<Vec<_>,_>>()?;
        Ok(json!(rows))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn update_match_status(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        use crate::{application::jobs::transition, domain::jobs::JobStatus};
        fn st(v: &str) -> Option<JobStatus> {
            Some(match v {
                "new" => JobStatus::New,
                "interested" => JobStatus::Interested,
                "applied" => JobStatus::Applied,
                "interviewing" => JobStatus::Interviewing,
                "offered" => JobStatus::Offered,
                "rejected" => JobStatus::Rejected,
                "ghosted" => JobStatus::Ghosted,
                "accepted" => JobStatus::Accepted,
                "declined" => JobStatus::Declined,
                _ => return None,
            })
        }
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let id = required(&v, "matchId")?;
        let next = required(&v, "status")?;
        let c = connection()?;
        let current: String = c
            .query_row(
                "SELECT tracking_status FROM job_matches WHERE id=?1",
                [id],
                |r| r.get(0),
            )
            .map_err(|e| {
                if matches!(e, rusqlite::Error::QueryReturnedNoRows) {
                    AppError::NotFound("match".into())
                } else {
                    e.into()
                }
            })?;
        transition(
            st(&current).ok_or_else(|| AppError::Internal)?,
            st(next).ok_or_else(|| AppError::Validation("invalid status".into()))?,
        )
        .map_err(|_| AppError::Conflict("invalid status transition".into()))?;
        c.execute(
            "UPDATE job_matches SET tracking_status=?1,updated_at=CURRENT_TIMESTAMP WHERE id=?2",
            rusqlite::params![next, id],
        )?;
        Ok(json!({"id":id,"trackingStatus":next}))
    })())
}

fn skill_json(s: &crate::domain::skills::Skill) -> Value {
    json!({"id":s.id,"name":s.name,"category":s.category,"description":s.description,"aliases":s.aliases,"prerequisites":s.prerequisites,"level":s.level,"resources":s.resources.iter().map(|r|json!({"kind":r.kind,"title":r.title,"source":r.source,"url":r.url,"estimatedHours":r.estimated_hours})).collect::<Vec<_>>()})
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn get_skill_graph(_payload: Option<Value>) -> Envelope<Value> {
    match crate::infra::skills::builtin_skills() {
        Ok(v) => Envelope::ok(json!(v.iter().map(skill_json).collect::<Vec<_>>())),
        Err(_) => Envelope::error(ErrorCode::Internal, "built-in skill catalog invalid"),
    }
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn search_skills(payload: Option<Value>) -> Envelope<Value> {
    let Some(v) = payload else {
        return Envelope::error(ErrorCode::Validation, "payload is required");
    };
    let Ok(q) = required(&v, "query") else {
        return Envelope::error(ErrorCode::Validation, "query is required");
    };
    match crate::infra::skills::builtin_skills() {
        Ok(v) => {
            let q = q.to_lowercase();
            Envelope::ok(json!(v
                .iter()
                .filter(|s| s.name.to_lowercase().contains(&q)
                    || s.aliases.iter().any(|a| a.to_lowercase().contains(&q)))
                .map(skill_json)
                .collect::<Vec<_>>()))
        }
        Err(_) => Envelope::error(ErrorCode::Internal, "built-in skill catalog invalid"),
    }
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn get_skill_resources(payload: Option<Value>) -> Envelope<Value> {
    let Some(v) = payload else {
        return Envelope::error(ErrorCode::Validation, "payload is required");
    };
    let Ok(id) = required(&v, "skillId") else {
        return Envelope::error(ErrorCode::Validation, "skillId is required");
    };
    match crate::infra::skills::builtin_skills(){Ok(v)=>match v.into_iter().find(|s|s.id==id){Some(s)=>Envelope::ok(json!(s.resources.iter().map(|r|json!({"kind":r.kind,"title":r.title,"source":r.source,"url":r.url,"estimatedHours":r.estimated_hours})).collect::<Vec<_>>())),None=>Envelope::error(ErrorCode::NotFound,"skill not found")},Err(_)=>Envelope::error(ErrorCode::Internal,"built-in skill catalog invalid")}
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn get_learning_paths_by_source(_payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let c = connection()?;
        let mut s=c.prepare("SELECT id,persona_id,target_gap,items,source_type,status FROM learning_paths ORDER BY created_at DESC")?;
        let rows=s.query_map([],|r|Ok(json!({"id":r.get::<_,String>(0)?,"personaId":r.get::<_,String>(1)?,"targetGap":r.get::<_,Option<String>>(2)?,"items":serde_json::from_str::<Value>(&r.get::<_,Option<String>>(3)?.unwrap_or_else(||"[]".into())).unwrap_or(json!([])),"sourceType":r.get::<_,Option<String>>(4)?,"status":r.get::<_,String>(5)?})))?.collect::<Result<Vec<_>,_>>()?;
        Ok(json!(rows))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn get_learning_path(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let query = required(&v, "skill")?.to_lowercase();
        let skill = crate::infra::skills::builtin_skills()
            .map_err(|_| AppError::Internal)?
            .into_iter()
            .find(|s| {
                s.id.to_lowercase() == query
                    || s.name.to_lowercase() == query
                    || s.aliases.iter().any(|a| a.to_lowercase() == query)
            })
            .ok_or_else(|| AppError::NotFound("skill".into()))?;
        let c = connection()?;
        let guidance = llm_generate(
            &c,
            format!(
                "为技能“{}”制定三步可执行学习路径。仅返回简洁中文，不虚构证书或成果。",
                skill.name
            ),
        )?;
        let items=skill.resources.iter().take(3).map(|r|json!({"id":stable_id("li",&[&skill.id,&r.url]),"skillId":skill.id,"title":r.title,"resourceUrl":r.url,"estimatedHours":r.estimated_hours,"status":"pending","source":r.source})).collect::<Vec<_>>();
        Ok(
            json!({"targetGap":skill.name,"sourceType":"llm_with_skill_graph","guidance":guidance,"items":items}),
        )
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn reframe_resume(payload: Option<Value>) -> Envelope<Value> {
    reframe_resume_with_cancel(payload, &crate::infra::llm::CancellationToken::default())
}
pub(crate) fn reframe_resume_with_cancel(
    payload: Option<Value>,
    cancel: &crate::infra::llm::CancellationToken,
) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let match_id = required(&v, "matchId")?;
        let c = connection()?;
        let (jd,persona):(String,String)=c.query_row("SELECT j.raw_text,m.persona_id FROM job_matches m JOIN job_descs j ON j.id=m.job_desc_id WHERE m.id=?1",[match_id],|r|Ok((r.get(0)?,r.get(1)?))).map_err(|e|if matches!(e,rusqlite::Error::QueryReturnedNoRows){AppError::NotFound("match".into())}else{e.into()})?;
        let exps = SqliteExperienceRepository::new(&c).list_confirmed("default")?;
        let mut rows = Vec::new();
        for exp in exps {
            let reframed=generate_for_persona(Some(&persona),format!("岗位JD：\n{}\n\n候选人原始经历：\n{}\n\n在不增加任何事实、数字、技能或职责的前提下，重述该经历以突出与岗位相关的部分。只返回重述正文。",jd,exp.raw_description),cancel)?;
            let id = stable_id("r", &[match_id, &exp.id]);
            c.execute("INSERT INTO job_match_experience_reframes(id,job_match_id,experience_id,original_summary,reframed_summary,reframing_strategy) VALUES(?1,?2,?3,?4,?5,'fact_preserving_llm') ON CONFLICT(job_match_id,experience_id) DO UPDATE SET reframed_summary=excluded.reframed_summary,reframing_strategy=excluded.reframing_strategy",rusqlite::params![id,match_id,exp.id,exp.raw_description,reframed])?;
            rows.push(json!({"id":id,"experienceId":exp.id,"originalSummary":exp.raw_description,"reframedSummary":reframed}));
        }
        Ok(json!({"matchId":match_id,"personaId":persona,"reframes":rows}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn get_reframe_results(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let c = connection()?;
        let mut s=c.prepare("SELECT id,job_match_id,experience_id,original_summary,reframed_summary,reframing_strategy FROM job_match_experience_reframes WHERE job_match_id=?1 ORDER BY created_at")?;
        let rows=s.query_map([required(&v,"matchId")?],|r|Ok(json!({"id":r.get::<_,String>(0)?,"matchId":r.get::<_,String>(1)?,"experienceId":r.get::<_,String>(2)?,"originalSummary":r.get::<_,String>(3)?,"reframedSummary":r.get::<_,String>(4)?,"reframingStrategy":r.get::<_,Option<String>>(5)?})))?.collect::<Result<Vec<_>,_>>()?;
        Ok(json!({"count":rows.len(),"reframes":rows}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn update_reframe(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let id = required(&v, "reframeId")?;
        let text = required(&v, "reframedSummary")?;
        let c = connection()?;
        if c.execute(
            "UPDATE job_match_experience_reframes SET reframed_summary=?1 WHERE id=?2",
            rusqlite::params![text, id],
        )? == 0
        {
            return Err(AppError::NotFound("reframe".into()));
        }
        Ok(json!({"id":id,"reframedSummary":text}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn reset_reframe(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let c = connection()?;
        if c.execute(
            "DELETE FROM job_match_experience_reframes WHERE id=?1",
            [required(&v, "reframeId")?],
        )? == 0
        {
            return Err(AppError::NotFound("reframe".into()));
        }
        Ok(json!({"deleted":true}))
    })())
}

#[cfg_attr(feature = "desktop", tauri::command)]
pub fn list_custom_skills(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.unwrap_or_else(|| json!({}));
        let owner = v
            .get("ownerId")
            .and_then(Value::as_str)
            .unwrap_or("default");
        let c = connection()?;
        let mut s=c.prepare("SELECT id,owner_id,name,category,description,aliases,prerequisites,level,resources FROM custom_skills WHERE owner_id=?1 ORDER BY name COLLATE NOCASE")?;
        let rows=s.query_map([owner],|r|Ok(json!({"id":r.get::<_,String>(0)?,"ownerId":r.get::<_,String>(1)?,"name":r.get::<_,String>(2)?,"category":r.get::<_,String>(3)?,"description":r.get::<_,String>(4)?,"aliases":serde_json::from_str::<Value>(&r.get::<_,String>(5)?).unwrap_or(json!([])),"prerequisites":serde_json::from_str::<Value>(&r.get::<_,String>(6)?).unwrap_or(json!([])),"level":r.get::<_,u8>(7)?,"resources":serde_json::from_str::<Value>(&r.get::<_,String>(8)?).unwrap_or(json!([]))})))?.collect::<Result<Vec<_>,_>>()?;
        Ok(json!(rows))
    })())
}
fn custom_skill_value(
    v: &Value,
) -> Result<(&str, &str, &str, &str, String, String, u8, String), AppError> {
    let id = required(v, "id")?;
    let owner = v
        .get("ownerId")
        .and_then(Value::as_str)
        .unwrap_or("default");
    let name = required(v, "name")?;
    let category = required(v, "category")?;
    let level = v.get("level").and_then(Value::as_u64).unwrap_or(1) as u8;
    if !(1..=3).contains(&level) {
        return Err(AppError::Validation("level must be 1..3".into()));
    }
    Ok((
        id,
        owner,
        name,
        category,
        v.get("aliases").cloned().unwrap_or(json!([])).to_string(),
        v.get("prerequisites")
            .cloned()
            .unwrap_or(json!([]))
            .to_string(),
        level,
        v.get("resources").cloned().unwrap_or(json!([])).to_string(),
    ))
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn create_custom_skill(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let s = v.get("skill").unwrap_or(&v);
        let (id, owner, name, category, aliases, pre, level, res) = custom_skill_value(s)?;
        let c = connection()?;
        c.execute("INSERT INTO custom_skills(id,owner_id,name,category,description,aliases,prerequisites,level,resources) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",rusqlite::params![id,owner,name,category,s.get("description").and_then(Value::as_str).unwrap_or(""),aliases,pre,level,res]).map_err(|e|if matches!(e,rusqlite::Error::SqliteFailure(_,Some(ref x))if x.contains("UNIQUE")){AppError::Conflict("custom skill name already exists".into())}else{e.into()})?;
        Ok(json!({"id":id}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn update_custom_skill(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let s = v.get("skill").unwrap_or(&v);
        let (id, owner, name, category, aliases, pre, level, res) = custom_skill_value(s)?;
        let c = connection()?;
        if c.execute("UPDATE custom_skills SET name=?1,category=?2,description=?3,aliases=?4,prerequisites=?5,level=?6,resources=?7,updated_at=CURRENT_TIMESTAMP WHERE id=?8 AND owner_id=?9",rusqlite::params![name,category,s.get("description").and_then(Value::as_str).unwrap_or(""),aliases,pre,level,res,id,owner])?==0{return Err(AppError::NotFound("custom skill".into()));}
        Ok(json!({"id":id}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn delete_custom_skill(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let c = connection()?;
        if c.execute(
            "DELETE FROM custom_skills WHERE id=?1 AND owner_id=?2",
            rusqlite::params![
                required(&v, "skillId")?,
                v.get("ownerId")
                    .and_then(Value::as_str)
                    .unwrap_or("default")
            ],
        )? == 0
        {
            return Err(AppError::NotFound("custom skill".into()));
        }
        Ok(json!({"deleted":true}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn simulate_skill_what_if(payload: Option<Value>) -> Envelope<Value> {
    let Some(v) = payload else {
        return Envelope::error(ErrorCode::Validation, "payload is required");
    };
    let parse = |key| str_vec(v.get(key));
    let r = crate::domain::skills::simulate_skills(
        &parse("requiredSkills"),
        &parse("currentSkills"),
        &parse("hypotheticalSkills"),
    );
    Envelope::ok(
        json!({"baselineScore":r.baseline_score,"simulatedScore":r.simulated_score,"delta":r.delta,"addedSkills":r.added_skills,"remainingMissing":r.remaining_missing}),
    )
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn update_learning_progress(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let id = required(&v, "itemId")?;
        let next = required(&v, "status")?;
        if !["pending", "in_progress", "completed", "skipped"].contains(&next) {
            return Err(AppError::Validation("invalid learning status".into()));
        }
        if next == "completed"
            && v.get("completionNote")
                .and_then(Value::as_str)
                .is_none_or(|x| x.trim().is_empty())
        {
            return Err(AppError::Validation("completionNote is required".into()));
        }
        let c = connection()?;
        let current: String = c
            .query_row(
                "SELECT status FROM learning_items WHERE id=?1 AND path_id=?2",
                rusqlite::params![id, required(&v, "pathId")?],
                |r| r.get(0),
            )
            .map_err(|e| {
                if matches!(e, rusqlite::Error::QueryReturnedNoRows) {
                    AppError::NotFound("learning item".into())
                } else {
                    e.into()
                }
            })?;
        let valid = current == next
            || matches!(
                (current.as_str(), next),
                ("pending", "in_progress" | "completed" | "skipped")
                    | ("in_progress", "completed" | "skipped")
            );
        if !valid {
            return Err(AppError::Conflict(
                "invalid learning status transition".into(),
            ));
        }
        c.execute("UPDATE learning_items SET status=?1,completion_note=COALESCE(?2,completion_note),updated_at=CURRENT_TIMESTAMP WHERE id=?3",rusqlite::params![next,v.get("completionNote").and_then(Value::as_str),id])?;
        Ok(json!({"itemId":id,"status":next}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn complete_learning_to_experience(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let item = required(&v, "itemId")?;
        let exp = required(&v, "experienceId")?;
        let mut c = connection()?;
        let tx = c.transaction()?;
        let (skill, title, note, status): (String, String, Option<String>, String) = tx
            .query_row(
                "SELECT skill_id,title,completion_note,status FROM learning_items WHERE id=?1",
                [item],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .map_err(|e| {
                if matches!(e, rusqlite::Error::QueryReturnedNoRows) {
                    AppError::NotFound("learning item".into())
                } else {
                    e.into()
                }
            })?;
        if status != "completed" {
            return Err(AppError::Conflict("learning item is not completed".into()));
        }
        let note = note
            .filter(|x| !x.trim().is_empty())
            .ok_or_else(|| AppError::Validation("completion note is required".into()))?;
        if tx.query_row(
            "SELECT EXISTS(SELECT 1 FROM learning_conversions WHERE item_id=?1)",
            [item],
            |r| r.get::<_, bool>(0),
        )? {
            return Err(AppError::Conflict("learning item already converted".into()));
        }
        tx.execute("INSERT INTO experiences(id,user_id,type,title,raw_description,skills_demonstrated,status,version) VALUES(?1,'default','project',?2,?3,?4,'confirmed',1)",rusqlite::params![exp,format!("学习成果：{title}"),note,json!([skill]).to_string()])?;
        tx.execute(
            "INSERT INTO learning_conversions(item_id,experience_id) VALUES(?1,?2)",
            rusqlite::params![item, exp],
        )?;
        tx.commit()?;
        Ok(json!({"experienceId":exp,"converted":true}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn reset_fit_score(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let c = connection()?;
        let er = SqliteExperienceRepository::new(&c);
        let pr = SqlitePersonaRepository::new(&c);
        let w = fit_scores::reset_override(
            &er,
            &pr,
            required(&v, "personaId")?,
            required(&v, "experienceId")?,
        )
        .map_err(AppError::from)?;
        Ok(
            json!({"experienceId":w.experience_id,"relevanceScore":w.relevance_score*100.0,"userOverridden":w.user_overridden}),
        )
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn delete_provider(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let name = required(&v, "name")?;
        let mut c = connection()?;
        let tx = c.transaction()?;
        let linked: i64 = tx.query_row(
            "SELECT count(*) FROM personas WHERE preferred_model=?1 OR preferred_model LIKE ?2",
            rusqlite::params![name, format!("{name}/%")],
            |r| r.get(0),
        )?;
        if linked > 0 {
            return Err(AppError::Conflict(format!(
                "provider is preferred by {linked} persona(s); change their preferred model first"
            )));
        }
        let target = tx
            .query_row(
                "SELECT credential_target FROM provider_configs WHERE name=?1",
                [name],
                |r| r.get::<_, String>(0),
            )
            .optional()?
            .ok_or_else(|| AppError::NotFound("provider".into()))?;
        WindowsCredentialStore
            .delete(&target)
            .map_err(AppError::from)?;
        tx.execute("DELETE FROM provider_configs WHERE name=?1", [name])?;
        tx.commit()?;
        Ok(json!({"deleted":true,"name":name}))
    })())
}
#[cfg_attr(feature = "desktop", tauri::command)]
pub fn open_external_url(payload: Option<Value>) -> Envelope<Value> {
    result((|| {
        let v = payload.ok_or_else(|| AppError::Validation("payload is required".into()))?;
        let url = consume_open_token(required(&v, "token")?)?;
        #[cfg(windows)]
        {
            std::process::Command::new("rundll32.exe")
                .args(["url.dll,FileProtocolHandler", &url])
                .spawn()
                .map_err(|_| AppError::Unavailable("failed to open system browser".into()))?;
        }
        #[cfg(not(windows))]
        {
            return Err(AppError::Unavailable(
                "external browser integration is only available in the Windows build".into(),
            ));
        }
        #[allow(unreachable_code)]
        Ok(json!({"opened":true,"url":url}))
    })())
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    pub(crate) static ENV_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    fn value<T: serde::Serialize>(v: T) -> Value {
        serde_json::to_value(v).unwrap()
    }
    #[derive(Default)]
    struct FakeSecrets(std::cell::RefCell<std::collections::BTreeMap<String, String>>);
    impl SecretStore for FakeSecrets {
        fn put(&self, p: &str, s: &str) -> Result<(), crate::application::ports::ApplicationError> {
            self.0.borrow_mut().insert(p.into(), s.into());
            Ok(())
        }
        fn get(&self, p: &str) -> Result<String, crate::application::ports::ApplicationError> {
            self.0.borrow().get(p).cloned().ok_or_else(|| {
                crate::application::ports::ApplicationError::NotFound("credential".into())
            })
        }
        fn exists(&self, p: &str) -> Result<bool, crate::application::ports::ApplicationError> {
            Ok(self.0.borrow().contains_key(p))
        }
        fn delete(&self, p: &str) -> Result<(), crate::application::ports::ApplicationError> {
            self.0.borrow_mut().remove(p);
            Ok(())
        }
    }
    #[test]
    fn credential_target_migration_is_isolated_and_never_plaintext_config() {
        let s = FakeSecrets::default();
        reconcile_credential_target(&s, None, "target/a", Some("secret-a")).unwrap();
        reconcile_credential_target(&s, None, "target/b", Some("secret-b")).unwrap();
        assert_eq!(s.get("target/a").unwrap(), "secret-a");
        assert_eq!(s.get("target/b").unwrap(), "secret-b");
        assert!(reconcile_credential_target(&s, Some("target/a"), "target/new", None).is_err());
        reconcile_credential_target(&s, Some("target/a"), "target/new", Some("replacement"))
            .unwrap();
        assert!(!s.exists("target/a").unwrap());
        assert_eq!(s.get("target/new").unwrap(), "replacement");
    }
    #[test]
    fn all_contract_slots_are_registered() {
        let source: Value =
            serde_json::from_str(include_str!("../../../contracts/commands/v1/commands.json"))
                .unwrap();
        let expected = source["commands"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v[0].as_str().unwrap())
            .collect::<Vec<_>>();
        assert_eq!(CONTRACT_COMMANDS.len(), 33);
        assert_eq!(expected, CONTRACT_COMMANDS);
    }
    #[test]
    fn external_url_token_is_bound_and_single_use() {
        let token = issue_open_token("https://jobs.example/role");
        assert_eq!(
            consume_open_token(&token).unwrap(),
            "https://jobs.example/role"
        );
        assert!(consume_open_token(&token).is_err());
    }
    #[test]
    fn local_commands_cover_success_validation_and_domain_error() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("commands.db");
        drop(crate::infra::db::Database::open_and_migrate(&path).unwrap());
        std::env::set_var("CAREERCRAFT_DB_PATH", &path);
        let p = value(create_persona(Some(
            json!({"id":"p1","name":"技术","capabilityWeights":{"rust":1.0}}),
        )));
        assert_eq!(p["success"], true);
        let e = value(save_experience(Some(
            json!({"newId":"e1","type":"work","title":"工程师","rawDescription":"Rust service","skillsDemonstrated":["rust"],"status":"confirmed"}),
        )));
        assert_eq!(e["success"], true);
        assert_eq!(
            value(get_experiences(None))["data"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            value(get_personas(None))["data"].as_array().unwrap().len(),
            1
        );
        assert_eq!(
            value(get_experiences_with_fit_score(Some(
                json!({"personaId":"p1"})
            )))["success"],
            true
        );
        assert_eq!(
            value(update_fit_score(Some(
                json!({"personaId":"p1","experienceId":"e1","score":25})
            )))["success"],
            true
        );
        assert_eq!(
            value(reset_fit_score(Some(
                json!({"personaId":"p1","experienceId":"e1"})
            )))["data"]["userOverridden"],
            false
        );
        assert_eq!(
            value(import_experiences(Some(
                json!({"format":"text","content":"第二段经历"})
            )))["data"]["count"],
            1
        );
        use base64::Engine;
        let encoded = base64::engine::general_purpose::STANDARD.encode("文件经历");
        assert_eq!(
            value(import_file(Some(
                json!({"fileName":"经历.txt","base64Content":encoded})
            )))["success"],
            true
        );
        assert_eq!(
            value(save_settings(Some(
                json!({"providers":[{"name":"local","baseUrl":"http://127.0.0.1:9","defaultModel":"test","credentialTarget":"local"}]})
            )))["success"],
            true
        );
        assert_eq!(
            value(get_settings(None))["data"]["providers"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            value(test_llm_connection(Some(json!({"name":"local"}))))["error"]["code"],
            "NOT_FOUND"
        );
        assert_eq!(
            value(delete_provider(Some(json!({"name":"local"}))))["success"],
            true
        );
        assert_eq!(
            value(delete_provider(Some(json!({"name":"local"}))))["error"]["code"],
            "NOT_FOUND"
        );
        let parsed = value(parse_jd("Rust Engineer\n5 years SQL".into()));
        assert_eq!(parsed["success"], true);
        let jid = parsed["data"]["id"].as_str().unwrap();
        let matched = value(match_job(Some(json!({"jobDescId":jid,"personaId":"p1"}))));
        assert_eq!(matched["success"], true);
        assert_eq!(value(list_jobs(None))["success"], true);
        assert_eq!(
            value(get_job_matches(Some(json!({"jobDescId":jid}))))["success"],
            true
        );
        assert_eq!(
            value(get_skill_graph(None))["data"]
                .as_array()
                .unwrap()
                .len(),
            51
        );
        assert_eq!(
            value(search_skills(Some(json!({"query":"rust"}))))["success"],
            true
        );
        assert_eq!(value(get_learning_paths_by_source(None))["success"], true);
        assert_eq!(value(save_experience(None))["error"]["code"], "VALIDATION");
        assert_eq!(
            value(get_persona_by_id(Some(json!({"personaId":"missing"}))))["error"]["code"],
            "NOT_FOUND"
        );
        assert_eq!(
            value(update_match_status(Some(
                json!({"matchId":"missing","status":"applied"})
            )))["error"]["code"],
            "NOT_FOUND"
        );
        assert_eq!(
            value(create_custom_skill(Some(
                json!({"id":"cs1","ownerId":"default","name":"提示工程","category":"technical","level":1})
            )))["success"],
            true
        );
        assert_eq!(
            value(list_custom_skills(None))["data"]
                .as_array()
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            value(update_custom_skill(Some(
                json!({"id":"cs1","ownerId":"default","name":"高级提示工程","category":"technical","level":2})
            )))["success"],
            true
        );
        assert_eq!(
            value(simulate_skill_what_if(Some(
                json!({"requiredSkills":["Rust","SQL"],"currentSkills":["Rust"],"hypotheticalSkills":["SQL"]})
            )))["data"]["delta"],
            50
        );
        {
            let c = connection().unwrap();
            c.execute("INSERT INTO learning_paths(id,persona_id,target_gap,status) VALUES('lp1','p1','Rust','active')",[]).unwrap();
            c.execute("INSERT INTO learning_items(id,path_id,skill_id,title,status) VALUES('li1','lp1','rust','实践','pending')",[]).unwrap();
        }
        assert_eq!(
            value(update_learning_progress(Some(
                json!({"pathId":"lp1","itemId":"li1","status":"completed","completionNote":"完成 CLI 项目"})
            )))["success"],
            true
        );
        assert_eq!(
            value(complete_learning_to_experience(Some(
                json!({"itemId":"li1","experienceId":"learn-exp"})
            )))["success"],
            true
        );
        assert_eq!(
            value(complete_learning_to_experience(Some(
                json!({"itemId":"li1","experienceId":"learn-exp-2"})
            )))["error"]["code"],
            "CONFLICT"
        );
        assert_eq!(
            value(delete_custom_skill(Some(
                json!({"ownerId":"default","skillId":"cs1"})
            )))["success"],
            true
        );
        assert_eq!(
            value(get_persona_by_id(Some(json!({"personaId":"p1"}))))["success"],
            true
        );
        assert_eq!(
            value(update_persona(Some(
                json!({"personaId":"p1","data":{"name":"架构师","identityStatement":"可靠系统"}})
            )))["data"]["name"],
            "架构师"
        );
        let match_id = matched["data"]["id"].as_str().unwrap();
        assert_eq!(
            value(update_match_status(Some(
                json!({"matchId":match_id,"status":"applied"})
            )))["success"],
            true
        );
        {
            let c = connection().unwrap();
            c.execute("INSERT INTO job_match_experience_reframes(id,job_match_id,experience_id,original_summary,reframed_summary) VALUES('rf1',?1,'e1','original','suggested')",[match_id]).unwrap();
        }
        assert_eq!(
            value(get_reframe_results(Some(json!({"matchId":match_id}))))["data"]["count"],
            1
        );
        assert_eq!(
            value(update_reframe(Some(
                json!({"reframeId":"rf1","reframedSummary":"edited"})
            )))["success"],
            true
        );
        assert_eq!(
            value(reset_reframe(Some(json!({"reframeId":"rf1"}))))["success"],
            true
        );
        assert_eq!(
            value(get_skill_resources(Some(
                json!({"skillId":"user_research"})
            )))["success"],
            true
        );
        assert_eq!(
            value(delete_job(Some(json!({"jobDescId":jid}))))["success"],
            true
        );
        assert_eq!(
            value(delete_experience(Some(
                json!({"experienceId":"e1","version":1})
            )))["success"],
            true
        );
        assert_eq!(
            value(delete_persona(Some(json!({"personaId":"p1"}))))["success"],
            true
        );
        std::env::remove_var("CAREERCRAFT_DB_PATH");
    }
    #[test]
    fn runtime_contract_vectors_reject_invalid_payloads_without_side_effects() {
        let _guard = ENV_LOCK.lock().unwrap();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("vectors.db");
        drop(crate::infra::db::Database::open_and_migrate(&path).unwrap());
        std::env::set_var("CAREERCRAFT_DB_PATH", &path);
        let reads: [(&str, fn(Option<Value>) -> Envelope<Value>); 7] = [
            ("getExperiences", get_experiences),
            ("getPersonas", get_personas),
            ("listJobs", list_jobs),
            ("getLearningPathsBySource", get_learning_paths_by_source),
            ("getSkillGraph", get_skill_graph),
            ("getSettings", get_settings),
            ("listCustomSkills", list_custom_skills),
        ];
        for (name, call) in reads {
            let v = value(call(None));
            assert_eq!(v["success"], true, "{name} must return a success envelope")
        }
        let invalid: [(&str, fn(Option<Value>) -> Envelope<Value>); 38] = [
            ("saveExperience", save_experience),
            ("deleteExperience", delete_experience),
            ("getPersonaById", get_persona_by_id),
            ("createPersona", create_persona),
            ("updatePersona", update_persona),
            ("deletePersona", delete_persona),
            ("getExperiencesWithFitScore", get_experiences_with_fit_score),
            ("updateFitScore", update_fit_score),
            ("generateResume", generate_resume),
            ("exportResumePDF", export_resume_pdf),
            ("chatRefineResume", chat_refine_resume),
            ("saveSettings", save_settings),
            ("testLLMConnection", test_llm_connection),
            ("importExperiences", import_experiences),
            ("importFile", import_file),
            ("matchJob", match_job),
            ("deleteJob", delete_job),
            ("getJobMatches", get_job_matches),
            ("updateMatchStatus", update_match_status),
            ("reframeResume", reframe_resume),
            ("getReframeResults", get_reframe_results),
            ("updateReframe", update_reframe),
            ("resetReframe", reset_reframe),
            ("getLearningPath", get_learning_path),
            ("getSkillResources", get_skill_resources),
            ("searchSkills", search_skills),
            ("createCustomSkill", create_custom_skill),
            ("updateCustomSkill", update_custom_skill),
            ("deleteCustomSkill", delete_custom_skill),
            ("simulateSkillWhatIf", simulate_skill_what_if),
            ("updateLearningProgress", update_learning_progress),
            (
                "completeLearningToExperience",
                complete_learning_to_experience,
            ),
            ("resetFitScore", reset_fit_score),
            ("deleteProvider", delete_provider),
            ("openExternalUrl", open_external_url),
            ("collectJobUrl", collect_job_url),
            ("listResumeVersions", list_resume_versions),
            ("restoreResumeVersion", restore_resume_version),
        ];
        for (name, call) in invalid {
            let v = value(call(None));
            assert_eq!(v["success"], false, "{name} accepted an invalid payload");
            let code = v["error"]["code"].as_str().unwrap_or("");
            assert!(
                ["VALIDATION", "NOT_FOUND", "CONFLICT"].contains(&code),
                "{name} returned forbidden code {code}"
            )
        }
        let parsed = value(parse_jd(" ".into()));
        assert_eq!(parsed["success"], false);
        assert_eq!(parsed["error"]["code"], "VALIDATION");
        let diff = value(diff_resume_versions(None));
        assert_eq!(diff["success"], false);
        assert_ne!(diff["error"]["code"], "UNAVAILABLE");
        std::env::remove_var("CAREERCRAFT_DB_PATH");
    }
}
