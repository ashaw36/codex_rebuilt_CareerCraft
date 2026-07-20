//! Complete built-in catalog parser (CC-FR-014). The versioned JSON is bundled.
use crate::domain::skills::{LearningResource, Skill, SkillError, SkillOrigin};
use serde::Deserialize;

const CATALOG: &str = include_str!("../../../assets/skill_graph_v1.json");
#[derive(Deserialize)]
struct Row {
    id: String,
    name: String,
    category: String,
    description: String,
    aliases: Vec<String>,
    prerequisites: Vec<String>,
    level: u8,
    resources: Vec<Resource>,
}
#[derive(Deserialize)]
struct Resource {
    #[serde(rename = "type")]
    kind: String,
    title: String,
    source: String,
    url: String,
    estimated_hours: u16,
}

pub fn builtin_skills() -> Result<Vec<Skill>, SkillError> {
    let rows: Vec<Row> = serde_json::from_str(CATALOG)
        .map_err(|e| SkillError::Invalid(format!("invalid skill catalog: {e}")))?;
    let values = rows
        .into_iter()
        .map(|v| Skill {
            id: v.id,
            name: v.name,
            category: v.category,
            description: v.description,
            aliases: v.aliases,
            prerequisites: v.prerequisites,
            level: v.level,
            resources: v
                .resources
                .into_iter()
                .map(|r| LearningResource {
                    kind: r.kind,
                    title: r.title,
                    source: r.source,
                    url: r.url,
                    estimated_hours: r.estimated_hours,
                })
                .collect(),
            origin: SkillOrigin::BuiltIn,
        })
        .collect::<Vec<_>>();
    crate::domain::skills::validate_graph(&values, 51)?;
    Ok(values)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn frozen_catalog_has_exactly_51_valid_nodes() {
        let skills = builtin_skills().unwrap();
        assert_eq!(skills.len(), 51);
        assert!(skills.iter().any(|v| v.id == "llm_applications"));
        assert!(skills
            .iter()
            .all(|v| !v.description.is_empty() && !v.resources.is_empty()));
        assert!(skills
            .iter()
            .flat_map(|v| &v.resources)
            .all(|r| r.url.starts_with("http")));
    }
}
