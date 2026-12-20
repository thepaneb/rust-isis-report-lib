//! Bundled agent skill text (Agent Skills `SKILL.md` format).

/// The bundled `isis-report` skill, embedded at compile time.
pub const AGENT_SKILL: &str = include_str!("../assets/skills/isis-report/SKILL.md");

/// Return the bundled `isis-report` skill text (Markdown with frontmatter).
///
/// The skill teaches an agent the payload contract, the output formats, the
/// PDF options, the security rules and the common pitfalls. It ships inside
/// the crate under `assets/skills/isis-report/SKILL.md`.
pub fn agent_skill() -> &'static str {
    AGENT_SKILL
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_skill_text_has_frontmatter() {
        let text = agent_skill();
        assert!(text.starts_with("---\nname: isis-report\n"), "{text}");
        assert!(text.contains("isis-report-lib"));
    }

    #[test]
    fn bundled_skill_matches_repository_copy() {
        let repository = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/isis-report/SKILL.md");
        if let Ok(text) = std::fs::read_to_string(&repository) {
            let normalize = |value: &str| value.replace("\r\n", "\n");
            assert_eq!(
                normalize(&text),
                normalize(agent_skill()),
                "update the crate asset copy of SKILL.md"
            );
        }
    }
}
