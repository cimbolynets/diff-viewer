//! `dv agents`: the agents that answer review comments, with their avatars.

use crate::args::AgentsArgs;
use crate::commands::{Failure, Out, write_json};
use crate::{Env, ipc, json, picture};
use dv_core::agents::{AgentError, Agents};

impl From<AgentError> for Failure {
    fn from(e: AgentError) -> Failure {
        Failure::Error(e.to_string())
    }
}

pub(crate) fn run(a: &AgentsArgs, env: &Env, out: Out) -> Result<(), Failure> {
    let agents = Agents::open(&env.state_dir);
    match a {
        AgentsArgs::List { json } => return list(&agents, *json, env, out),
        AgentsArgs::Add { name, avatar } => {
            let avatar = match avatar {
                None => None,
                Some(path) => {
                    let path = env.cwd.join(path);
                    if !path.is_file() {
                        return Err(Failure::Error(format!("no file {}", path.display())));
                    }
                    Some(picture::avatar(&path).ok_or_else(|| Failure::Error(format!("not an image: {}", path.display())))?)
                }
            };
            let new = agents.add(name, avatar.as_deref())?;
            writeln!(out, "{} {}", if new { "Added" } else { "Updated" }, name.trim())?;
        }
        AgentsArgs::Remove { name } => writeln!(out, "Removed {}", agents.remove(name)?)?,
    }
    // The open app shows the change; one that isn't running reads the list when it starts.
    let _ = ipc::send_timeout(&env.socket, &ipc::Request::Agents {}, crate::comments::NOTIFY_TIMEOUT);
    Ok(())
}

fn list(agents: &Agents, as_json: bool, env: &Env, out: Out) -> Result<(), Failure> {
    let all = agents.list()?;
    if as_json {
        let agents = all.iter().map(|a| json::Agent { name: a.name.clone(), avatar: agents.avatar(a) }).collect();
        return write_json(out, env, &json::Agents { agents });
    }
    if all.is_empty() {
        writeln!(out, "No agents: add one with {} agents add NAME [--avatar FILE]", env.command)?;
    }
    let wide = all.iter().map(|a| a.name.chars().count()).max().unwrap_or(0);
    for a in &all {
        let avatar = if agents.avatar(a).is_some() { "avatar" } else { "no avatar" };
        writeln!(out, "{}  {}", env.ink.bold(format!("{:<wide$}", a.name)), env.ink.dim(avatar))?;
    }
    Ok(())
}
