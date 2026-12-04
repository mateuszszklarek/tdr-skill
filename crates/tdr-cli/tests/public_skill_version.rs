//! The skill is released with the CLI: it names the `tdr` version it is for, and its
//! first step checks for that version.

use std::fs;
use std::path::Path;

fn skill() -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/tdr/SKILL.md"))
        .expect("the skill is readable")
}

/// `major.minor` of this build's version, which is the workspace version.
fn release() -> String {
    let version = env!("CARGO_PKG_VERSION");
    let mut parts = version.split('.');
    let major = parts.next().expect("a major version");
    let minor = parts.next().expect("a minor version");
    format!("{major}.{minor}")
}

#[test]
fn the_skill_names_the_release_and_the_cli_version_it_is_for() {
    let release = release();
    let line = format!("Version {release}, for `tdr` {release}.x.");
    assert!(
        skill().lines().any(|text| text == line),
        "SKILL.md has no line `{line}`"
    );
}

#[test]
fn the_skills_first_step_checks_the_cli_version() {
    let skill = skill();
    let step = skill
        .split("\n## ")
        .find(|section| section.starts_with("1. "))
        .expect("the skill has a step 1");
    let expected = format!("`{}.x`", release());
    assert!(step.contains("tdr --version"), "{step}");
    assert!(
        step.contains(&expected),
        "step 1 does not check {expected}: {step}"
    );
}
