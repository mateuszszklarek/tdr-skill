//! The skill's commands run under a host that may allow `tdr` and nothing else (campaign 1,
//! run-025): each command it shows is one plain `tdr` call, and it tells the agent to run
//! them that way and to rerun a refused command on its own.

use std::fs;
use std::path::Path;

fn skill() -> String {
    fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/tdr/SKILL.md"))
        .expect("the skill is readable")
}

/// The lines of every fenced `bash` block in the skill.
fn command_lines(skill: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut inside = false;
    for line in skill.lines() {
        match (inside, line.trim()) {
            (false, "```bash") => inside = true,
            (true, "```") => inside = false,
            (true, command) if !command.is_empty() => lines.push(command),
            _ => {}
        }
    }
    lines
}

#[test]
fn every_command_the_skill_shows_is_one_plain_tdr_call() {
    let skill = skill();
    let commands = command_lines(&skill);
    assert!(!commands.is_empty(), "the skill shows no commands");
    for command in commands {
        assert!(command.starts_with("tdr "), "not a tdr call: {command}");
        for joiner in ["&&", "||", ";", "|", "$", "`", "cd "] {
            assert!(!command.contains(joiner), "`{joiner}` in: {command}");
        }
    }
}

#[test]
fn the_skill_tells_the_agent_to_run_each_command_alone_and_rerun_a_refused_one() {
    let skill = skill();
    let section = skill
        .split("\n## ")
        .find(|section| section.starts_with("Running commands"))
        .expect("the skill has a `Running commands` section");
    for phrase in [
        "on its own",
        "`cd`",
        "`&&`",
        "`;`",
        "shell variables",
        "rerun it on its own",
    ] {
        assert!(section.contains(phrase), "missing {phrase:?}: {section}");
    }
}
