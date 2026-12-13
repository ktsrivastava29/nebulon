//! "btw" side questions: ask Claude something about a session without adding
//! to that session's conversation. Runs `claude -p` in the session's folder,
//! resuming its conversation as a throwaway fork (`--fork-session
//! --no-session-persistence`), so Claude knows the context but nothing is
//! written back and no new conversation appears in Claude Code's history.
//! Read-only tools only: a side question can look at files, never change them.

use crate::claude;
use crate::model::{SessionKind, SessionSpec, Settings};
use crate::platform::EnvInfo;
use anyhow::{anyhow, bail, Context, Result};
use std::io::Read;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const READ_ONLY_TOOLS: &str = "Read,Grep,Glob";
const LIMIT: Duration = Duration::from_secs(300);

/// Earlier side questions and answers in this panel, oldest first.
pub type Thread = Vec<(String, String)>;

pub fn prompt(question: &str, thread: &Thread) -> String {
    let mut p = String::from(
        "This is a quick side question from the user (\"by the way\"). Answer it briefly and directly. \
         Don't continue or change the main task, and don't edit files.\n\n",
    );
    if !thread.is_empty() {
        p.push_str("Earlier side questions in this thread:\n");
        for (q, a) in thread.iter().rev().take(6).rev() {
            p.push_str(&format!("Q: {q}\nA: {a}\n\n"));
        }
    }
    p.push_str("Question: ");
    p.push_str(question.trim());
    p
}

/// The prompt itself goes on stdin, so it never meets argument parsing or quoting.
pub fn args(spec: &SessionSpec, model: Option<&str>, resume: bool) -> Vec<String> {
    let mut a: Vec<String> = vec!["-p".into(), "--output-format=text".into(), "--no-session-persistence".into()];
    if resume {
        if let Some(id) = &spec.claude_session_id {
            a.extend(["--resume".into(), id.clone(), "--fork-session".into()]);
        }
    }
    if let Some(m) = model.filter(|m| claude::valid_model(m)) {
        a.push(format!("--model={m}"));
    }
    a.push(format!("--tools={READ_ONLY_TOOLS}"));
    a.push(format!("--allowedTools={READ_ONLY_TOOLS}"));
    a.push("--permission-mode=default".into());
    a
}

pub fn ask(spec: &SessionSpec, settings: &Settings, env: &EnvInfo, model: Option<&str>, question: &str, thread: &Thread) -> Result<String> {
    if spec.kind != SessionKind::Claude {
        bail!("Side questions work in Claude sessions");
    }
    if question.trim().is_empty() {
        bail!("Type a question first");
    }
    let program = crate::platform::resolve_program(&settings.claude_command, &env.path_env)
        .ok_or_else(|| anyhow!("Claude Code CLI `{}` not found", settings.claude_command))?;
    let resume = spec.claude_session_id.as_deref().is_some_and(|id| claude::transcript_exists(&env.home, &spec.cwd, id));

    let mut cmd = Command::new(program);
    cmd.args(args(spec, model, resume))
        .current_dir(&spec.cwd)
        .env("PATH", &env.path_env)
        .env_remove("NEBULON_SESSION_ID")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    let mut child = cmd.spawn().context("couldn't start Claude Code")?;
    {
        use std::io::Write;
        let mut stdin = child.stdin.take().ok_or_else(|| anyhow!("no stdin"))?;
        stdin.write_all(prompt(question, thread).as_bytes())?;
    }
    let mut out = child.stdout.take().ok_or_else(|| anyhow!("no stdout"))?;
    let mut err = child.stderr.take().ok_or_else(|| anyhow!("no stderr"))?;
    let reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = out.read_to_string(&mut s);
        s
    });
    let err_reader = std::thread::spawn(move || {
        let mut s = String::new();
        let _ = err.read_to_string(&mut s);
        s
    });
    let start = Instant::now();
    let status = loop {
        if let Some(st) = child.try_wait()? {
            break st;
        }
        if start.elapsed() > LIMIT {
            let _ = child.kill();
            bail!("No answer after 5 minutes, so the side question was stopped");
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    let text = reader.join().unwrap_or_default();
    let errs = err_reader.join().unwrap_or_default();
    if !status.success() {
        let msg = errs.lines().chain(text.lines()).find(|l| !l.trim().is_empty()).unwrap_or("Claude Code stopped with an error");
        bail!("{}", msg.trim());
    }
    Ok(text.trim().to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn args_fork_without_saving() {
        let spec = SessionSpec { claude_session_id: Some("0cbb5f4f-55cd-4018-a699-1c544429b823".into()), ..Default::default() };
        let a = args(&spec, Some("haiku"), true);
        let j = a.join(" ");
        assert!(j.contains("--resume 0cbb5f4f-55cd-4018-a699-1c544429b823 --fork-session"));
        assert!(j.contains("--no-session-persistence") && j.contains("--tools=Read,Grep,Glob") && j.contains("--model=haiku"));
        assert!(!args(&spec, Some("bad model;rm"), false).join(" ").contains("--resume"));
        assert!(!args(&spec, Some("bad model;rm"), false).join(" ").contains("--model"));
    }

    #[test]
    fn prompt_keeps_recent_thread() {
        let t: Thread = (0..10).map(|i| (format!("q{i}"), format!("a{i}"))).collect();
        let p = prompt("now?", &t);
        assert!(p.contains("q9") && p.contains("q4") && !p.contains("q3") && p.ends_with("Question: now?"));
    }
}
