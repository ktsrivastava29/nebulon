//! Built-in workspace blueprints. User templates live in the workspace file.

use crate::model::*;

fn s(name: &str, role: &str, isolate: bool, prompt: Option<&str>) -> TemplateSession {
    TemplateSession {
        name: name.into(),
        rel_cwd: String::new(),
        kind: SessionKind::Claude,
        role: Some(role.into()),
        isolate,
        initial_prompt: prompt.map(Into::into),
        ..Default::default()
    }
}

pub fn builtin() -> Vec<Template> {
    vec![
        Template {
            id: "builtin:builder-tester".into(),
            name: "Builder + Tester".into(),
            description: "A top-tier builder implements; a cheap, fast tester verifies and reports back via `nebulon send`.".into(),
            layout: Layout::Columns,
            builtin: true,
            sessions: vec![
                s("builder", "builder", false, None),
                s(
                    "tester",
                    "tester",
                    false,
                    Some("You are the tester. Wait for my instructions. When asked to verify, run the project's tests/linters, then report a concise pass/fail summary to the builder with `nebulon send builder \"...\"`."),
                ),
            ],
        },
        Template {
            id: "builtin:architect-squad".into(),
            name: "Architect + 2 Builders + Reviewer".into(),
            description: "Architect plans, two builders work in isolated git worktrees (no edit conflicts), reviewer checks diffs.".into(),
            layout: Layout::Grid,
            builtin: true,
            sessions: vec![
                s("architect", "architect", false, None),
                s("builder-a", "builder", true, None),
                s("builder-b", "builder", true, None),
                s("reviewer", "reviewer", false, None),
            ],
        },
        Template {
            id: "builtin:solo-shell".into(),
            name: "Claude + Shell".into(),
            description: "One Claude session next to a plain shell in the same folder.".into(),
            layout: Layout::Columns,
            builtin: true,
            sessions: vec![
                s("claude", "builder", false, None),
                TemplateSession { name: "shell".into(), kind: SessionKind::Shell, ..Default::default() },
            ],
        },
    ]
}
