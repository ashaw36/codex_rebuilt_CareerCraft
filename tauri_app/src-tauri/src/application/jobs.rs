//! JD parsing, job workflow and URL fallback use cases (CC-FR-009..012/020).
use crate::domain::jobs::{JobStatus, ParsedJob};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum JobWorkflowError {
    InvalidTransition,
    EmptyDescription,
}

pub fn transition(current: JobStatus, next: JobStatus) -> Result<JobStatus, JobWorkflowError> {
    current
        .can_transition_to(next)
        .then_some(next)
        .ok_or(JobWorkflowError::InvalidTransition)
}

/// Deterministic local parser used immediately and as a fallback when LLM parsing is unavailable.
/// It deliberately preserves `raw_text`; an LLM adapter may enrich but never replace user input.
pub fn parse_jd_locally(text: &str) -> Result<ParsedJob, JobWorkflowError> {
    let raw = text.trim();
    if raw.is_empty() {
        return Err(JobWorkflowError::EmptyDescription);
    }
    let lower = raw.to_lowercase();
    let known_skills = [
        "rust",
        "python",
        "java",
        "javascript",
        "typescript",
        "sql",
        "aws",
        "azure",
        "docker",
        "kubernetes",
        "react",
        "vue",
        "tauri",
    ];
    let required_skills = known_skills
        .iter()
        .filter(|skill| lower.contains(**skill))
        .map(|v| (*v).to_string())
        .collect();
    let minimum_years = extract_years(&lower);
    let mut lines = raw.lines().map(str::trim).filter(|line| !line.is_empty());
    let title = lines.next().map(str::to_owned);
    Ok(ParsedJob {
        title,
        required_skills,
        minimum_years,
        raw_text: raw.to_owned(),
        ..Default::default()
    })
}

fn extract_years(value: &str) -> Option<f32> {
    for token in value.split(|c: char| !(c.is_ascii_digit() || c == '.')) {
        if token.is_empty() {
            continue;
        }
        if let Ok(years) = token.parse::<f32>() {
            if (0.0..=50.0).contains(&years) {
                return Some(years);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn local_parser_is_available_without_network() {
        let parsed =
            parse_jd_locally("Senior Rust Engineer\nRequires 5 years, SQL and Docker").unwrap();
        assert_eq!(parsed.title.as_deref(), Some("Senior Rust Engineer"));
        assert_eq!(parsed.minimum_years, Some(5.0));
        assert_eq!(parsed.required_skills, vec!["rust", "sql", "docker"]);
    }
    #[test]
    fn rejects_invalid_status_regression() {
        assert_eq!(
            transition(JobStatus::Accepted, JobStatus::New),
            Err(JobWorkflowError::InvalidTransition)
        );
    }
}
