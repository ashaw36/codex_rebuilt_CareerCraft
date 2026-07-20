pub struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}
pub const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "legacy_baseline",
        sql: include_str!("migrations/0001_legacy_baseline.sql"),
    },
    Migration {
        version: 2,
        name: "provider_resume",
        sql: include_str!("migrations/0002_provider_resume.sql"),
    },
    Migration {
        version: 3,
        name: "resume_versions",
        sql: include_str!("migrations/0003_resume_versions.sql"),
    },
    Migration {
        version: 4,
        name: "skills_learning_tasks",
        sql: include_str!("migrations/0004_skills_learning_tasks.sql"),
    },
];
