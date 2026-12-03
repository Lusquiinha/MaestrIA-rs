use serde_json::Value;

use super::model::Session;

#[derive(Clone, Debug, PartialEq)]
pub struct Folder {
    pub name: String,
    pub root: String,
    pub is_repo: bool,
    pub branch: String,
    pub workspaces: Vec<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Workspace {
    pub id: String,
    pub name: String,
    pub roots: Vec<String>,
    pub root: Option<String>,
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(Value::as_str).unwrap_or_default().to_owned()
}

fn strings(v: &Value, k: &str) -> Vec<String> {
    v.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(Value::as_str).map(str::to_owned).collect()).unwrap_or_default()
}

pub fn folders_of(v: &Value) -> Vec<Folder> {
    let Some(list) = v.as_array() else { return Vec::new() };
    list.iter()
        .filter(|f| f.get("root").and_then(Value::as_str).is_some())
        .map(|f| Folder {
            name: s(f, "name"),
            root: s(f, "root"),
            is_repo: f.get("isRepo").and_then(Value::as_bool).unwrap_or(false),
            branch: s(f, "branch"),
            workspaces: strings(f, "workspaces"),
        })
        .collect()
}

pub fn workspaces_of(v: &Value, folders: &[Folder]) -> Vec<Workspace> {
    let mut out: Vec<Workspace> = match v.as_array() {
        Some(list) => list
            .iter()
            .map(|w| {
                let name = s(w, "name");
                let id = s(w, "id");
                Workspace { id: if id.is_empty() { name.clone() } else { id }, name, roots: strings(w, "folders"), root: None }
            })
            .collect(),
        None => {
            let mut by_name: Vec<Workspace> = Vec::new();
            for f in folders {
                for n in &f.workspaces {
                    match by_name.iter_mut().find(|w| &w.name == n) {
                        Some(w) => w.roots.push(f.root.clone()),
                        None => by_name.push(Workspace { id: n.clone(), name: n.clone(), roots: vec![f.root.clone()], root: None }),
                    }
                }
            }
            by_name
        }
    };
    for w in &mut out {
        find_root(w, folders);
    }
    out
}

fn inside(path: &str, parent: &str) -> bool {
    path.starts_with(&format!("{}/", parent.trim_end_matches('/')))
}

fn find_root(w: &mut Workspace, folders: &[Folder]) {
    let candidates: Vec<&Folder> = folders.iter().filter(|f| f.workspaces.contains(&w.name) && !w.roots.contains(&f.root)).collect();
    let around = candidates.iter().find(|f| !w.roots.is_empty() && w.roots.iter().all(|r| inside(r, &f.root)));
    w.root = around.or(candidates.first()).map(|f| f.root.clone());
    if w.root.is_some() || w.roots.len() < 2 {
        return;
    }
    let parent = w.roots.iter().find(|p| w.roots.iter().all(|r| r == *p || inside(r, p))).cloned();
    if let Some(p) = parent {
        w.roots.retain(|r| *r != p);
        w.root = Some(p);
    }
}

impl Workspace {
    fn owns(&self, root: &str) -> bool {
        self.root.as_deref() == Some(root) || self.roots.iter().any(|r| r == root)
    }
}

#[derive(Debug, PartialEq)]
pub struct Branch {
    pub folder: Folder,
    pub sessions: Vec<usize>,
}

#[derive(Debug, PartialEq)]
pub enum Group {
    Workspace { ws: Workspace, direct: Vec<usize>, folders: Vec<Branch> },
    Folder(Branch),
    Loose(Vec<usize>),
}

impl Group {
    pub fn key(&self) -> String {
        match self {
            Group::Workspace { ws, .. } => format!("ws:{}", ws.id),
            Group::Folder(b) => format!("folder:{}", b.folder.root),
            Group::Loose(_) => "loose".into(),
        }
    }

    pub fn sessions(&self) -> Vec<usize> {
        match self {
            Group::Workspace { direct, folders, .. } => direct.iter().chain(folders.iter().flat_map(|b| &b.sessions)).copied().collect(),
            Group::Folder(b) => b.sessions.clone(),
            Group::Loose(s) => s.clone(),
        }
    }
}

pub fn groups(sessions: &[Session], folders: &[Folder], workspaces: &[Workspace]) -> Vec<Group> {
    let of = |root: &str| -> Vec<usize> { (0..sessions.len()).filter(|i| sessions[*i].folder_root() == root).collect() };
    let mut out = Vec::new();
    let mut seen: Vec<&str> = Vec::new();
    for f in folders {
        let owners: Vec<&Workspace> = workspaces.iter().filter(|w| w.owns(&f.root)).collect();
        if owners.is_empty() {
            let b = Branch { folder: f.clone(), sessions: of(&f.root) };
            if !b.sessions.is_empty() {
                out.push(Group::Folder(b));
            }
            continue;
        }
        for w in owners {
            if seen.contains(&w.id.as_str()) {
                continue;
            }
            seen.push(&w.id);
            let direct = w.root.as_deref().map(of).unwrap_or_default();
            let branches: Vec<Branch> = w
                .roots
                .iter()
                .filter_map(|r| folders.iter().find(|f| &f.root == r))
                .map(|f| Branch { folder: f.clone(), sessions: of(&f.root) })
                .filter(|b| !b.sessions.is_empty())
                .collect();
            if !direct.is_empty() || !branches.is_empty() {
                out.push(Group::Workspace { ws: w.clone(), direct, folders: branches });
            }
        }
    }
    let placed: Vec<usize> = out.iter().flat_map(Group::sessions).collect();
    let loose: Vec<usize> = (0..sessions.len()).filter(|i| !placed.contains(i)).collect();
    if !loose.is_empty() {
        out.push(Group::Loose(loose));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn session(id: &str, folder: &str) -> Session {
        Session { raw: json!({ "id": id, "folder": folder }) }
    }

    fn folders() -> Vec<Folder> {
        folders_of(&json!([
            { "name": "api", "root": "/r/api", "workspaces": [] },
            { "name": "uplii", "root": "/r/uplii", "workspaces": ["Uplii"] },
            { "name": "web", "root": "/r/uplii/web", "workspaces": ["Uplii"], "isRepo": true, "branch": "main" },
            { "name": "app", "root": "/r/uplii/app", "workspaces": ["Uplii"] },
        ]))
    }

    #[test]
    fn a_workspace_from_a_parent_folder_holds_its_own_sessions_and_its_repos() {
        let f = folders();
        let ws = workspaces_of(&json!([{ "id": "w1", "name": "Uplii", "folders": ["/r/uplii/web", "/r/uplii/app"] }]), &f);
        assert_eq!(ws[0].root.as_deref(), Some("/r/uplii"));
        let s = vec![session("a", "/r/uplii/web"), session("b", "/r/uplii"), session("c", "/r/api"), session("d", "/tmp")];
        let g = groups(&s, &f, &ws);
        assert_eq!(g.len(), 3);
        assert!(matches!(&g[0], Group::Folder(b) if b.folder.name == "api" && b.sessions == [2]));
        let Group::Workspace { ws, direct, folders } = &g[1] else { panic!("{g:?}") };
        assert_eq!((ws.name.as_str(), direct.as_slice()), ("Uplii", [1].as_slice()));
        assert_eq!(folders.iter().map(|b| b.folder.name.as_str()).collect::<Vec<_>>(), ["web"]);
        assert_eq!(g[2], Group::Loose(vec![3]));
    }

    #[test]
    fn without_workspaces_list_they_come_from_each_folder_and_the_parent_is_found() {
        let f = folders();
        let ws = workspaces_of(&Value::Null, &f);
        assert_eq!(ws.len(), 1);
        assert_eq!(ws[0].root.as_deref(), Some("/r/uplii"));
        assert_eq!(ws[0].roots, ["/r/uplii/web", "/r/uplii/app"]);
    }

    #[test]
    fn folders_without_sessions_are_left_out() {
        let f = folders();
        let ws = workspaces_of(&Value::Null, &f);
        assert!(groups(&[], &f, &ws).is_empty());
    }
}
