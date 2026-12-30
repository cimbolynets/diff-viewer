//! The agents that answer review comments: their names and avatars, kept in the app's folder.
//! A message carries its author's name; the avatar is looked up by it, so it shows on what was
//! written before it was set, too.

use crate::files::{FileError, io_at, lock, read_json, sha, write_atomic, write_json};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::{fs, io};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agent {
    pub name: String,
    /// The avatar's file in the agents' folder, a square PNG.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    avatar: Option<String>,
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("{0}")]
    Name(&'static str),
    #[error("no agent {0}")]
    Missing(String),
    #[error(transparent)]
    File(#[from] FileError),
}

type Result<T> = std::result::Result<T, AgentError>;

const LIST: &str = "agents.json";
/// Longest name, in characters.
const MAX_NAME: usize = 40;

#[derive(Default, Serialize, Deserialize)]
struct ListFile {
    agents: Vec<Agent>,
}

/// The registered agents.
pub struct Agents {
    dir: PathBuf,
}

impl Agents {
    /// Those under the app's folder `state_dir`. Creates nothing.
    pub fn open(state_dir: &Path) -> Agents {
        Agents { dir: state_dir.join("agents") }
    }

    /// All of them, by name.
    pub fn list(&self) -> Result<Vec<Agent>> {
        Ok(self.read()?.agents)
    }

    /// The agent called `name`, in any case.
    pub fn find(&self, name: &str) -> Result<Option<Agent>> {
        Ok(self.list()?.into_iter().find(|a| same(&a.name, name)))
    }

    pub fn avatar(&self, agent: &Agent) -> Option<PathBuf> {
        Some(self.dir.join(agent.avatar.as_ref()?))
    }

    /// Registers `name` with `avatar` (a square PNG), or changes the one registered already,
    /// which keeps its avatar if none is given. Whether it is new.
    pub fn add(&self, name: &str, avatar: Option<&[u8]>) -> Result<bool> {
        let name = clean_name(name)?;
        dv_platform::files().create_private_folders(&self.dir).map_err(io_at(&self.dir))?;
        let _lock = lock(&self.dir)?;
        let mut file = self.read()?;
        let avatar = match avatar {
            Some(png) => {
                let kept = format!("{}.png", sha(png));
                write_atomic(&self.dir.join(&kept), png)?;
                Some(kept)
            }
            None => None,
        };
        let known = file.agents.iter().position(|a| same(&a.name, &name));
        let mut old = None;
        match known {
            Some(i) => {
                let a = &mut file.agents[i];
                a.name = name;
                if avatar.is_some() && avatar != a.avatar {
                    old = std::mem::replace(&mut a.avatar, avatar);
                }
            }
            None => file.agents.push(Agent { name, avatar }),
        }
        file.agents.sort_by_key(|a| a.name.to_lowercase());
        write_json(&self.dir.join(LIST), &file)?;
        self.drop_avatar(old, &file);
        Ok(known.is_none())
    }

    /// Takes agent `name` off the list; what it wrote stays. Its name as it was registered.
    pub fn remove(&self, name: &str) -> Result<String> {
        let missing = || AgentError::Missing(name.trim().to_owned());
        if !self.dir.exists() {
            return Err(missing());
        }
        let _lock = lock(&self.dir)?;
        let mut file = self.read()?;
        let i = file.agents.iter().position(|a| same(&a.name, name)).ok_or_else(missing)?;
        let gone = file.agents.remove(i);
        write_json(&self.dir.join(LIST), &file)?;
        self.drop_avatar(gone.avatar, &file);
        Ok(gone.name)
    }

    fn read(&self) -> Result<ListFile> {
        match read_json(&self.dir.join(LIST)) {
            Err(e) if e.source.kind() == io::ErrorKind::NotFound => Ok(ListFile::default()),
            r => Ok(r?),
        }
    }

    /// Deletes an avatar that no agent has any more.
    fn drop_avatar(&self, avatar: Option<String>, file: &ListFile) {
        if let Some(a) = avatar.filter(|a| !file.agents.iter().any(|x| x.avatar.as_ref() == Some(a))) {
            let _ = fs::remove_file(self.dir.join(a));
        }
    }
}

/// Whether two names are the same agent's.
pub fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// A name an agent can have: one line, and not what the user is called.
pub fn clean_name(name: &str) -> Result<String> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AgentError::Name("the name is empty"));
    }
    if name.chars().any(char::is_control) || name.chars().count() > MAX_NAME {
        return Err(AgentError::Name("a name is one line of at most 40 characters"));
    }
    if same(name, "you") || same(name, "user") {
        return Err(AgentError::Name("that name is the user's"));
    }
    Ok(name.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn files(dir: &Path) -> Vec<String> {
        let mut v: Vec<String> = fs::read_dir(dir.join("agents")).unwrap().map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        v.retain(|n| n.ends_with(".png"));
        v
    }

    #[test]
    fn agents_are_kept_by_name() {
        let dir = tempfile::tempdir().unwrap();
        let agents = Agents::open(dir.path());
        assert_eq!(agents.list().unwrap(), []);
        assert!(!dir.path().join("agents").exists(), "reading creates nothing");
        assert!(matches!(agents.remove("Claude"), Err(AgentError::Missing(n)) if n == "Claude"));

        assert!(agents.add(" codex ", None).unwrap());
        assert!(agents.add("Claude", Some(b"one")).unwrap());
        let names = || agents.list().unwrap().into_iter().map(|a| a.name).collect::<Vec<_>>();
        assert_eq!(names(), ["Claude", "codex"]);
        let avatar = |name: &str| agents.avatar(&agents.find(name).unwrap().unwrap()).map(|p| fs::read(p).unwrap());
        assert_eq!((avatar("claude"), avatar("Codex")), (Some(b"one".to_vec()), None));

        // Again: the avatar stays unless a new one is given, and the spelling follows.
        assert!(!agents.add("Codex", None).unwrap());
        assert!(!agents.add("Claude", None).unwrap());
        assert_eq!((names(), avatar("Claude")), (vec!["Claude".to_owned(), "Codex".into()], Some(b"one".to_vec())));
        assert!(!agents.add("Claude", Some(b"two")).unwrap());
        assert_eq!((avatar("Claude"), files(dir.path()).len()), (Some(b"two".to_vec()), 1), "the old one is gone");
        agents.add("Codex", Some(b"two")).unwrap();
        assert_eq!(agents.remove("CLAUDE").unwrap(), "Claude");
        assert_eq!((names(), avatar("Codex")), (vec!["Codex".to_owned()], Some(b"two".to_vec())), "a shared one stays");
    }

    #[test]
    fn names() {
        for bad in ["", "  ", "a\nb", "You", " user ", &"x".repeat(41)] {
            assert!(clean_name(bad).is_err(), "{bad:?}");
        }
        assert_eq!(clean_name(" GPT 5 ").unwrap(), "GPT 5");
    }
}
