use mx_core::json::Obj;
use serde_json::Value;

use super::{ManifestError, PluginCommand};
use crate::chord::Chord;

#[derive(Debug, Clone, PartialEq)]
pub struct PluginKeybinding {
    pub plugin_id: String,
    pub command: String,
    pub key: Option<Chord>,
    pub args: Option<Value>,
    pub title: Option<String>,
    pub index: usize,
}

impl PluginKeybinding {
    pub fn binding_id(&self) -> String {
        format!("{}:{}#{}", self.plugin_id, self.command, self.index)
    }

    pub fn full_command(&self) -> String {
        format!("{}/{}", self.plugin_id, self.command)
    }

    pub fn chord_in(&self, overrides: &Obj) -> Option<Chord> {
        match overrides.get(&self.binding_id()) {
            Some(Value::String(id)) if id.is_empty() => None,
            Some(Value::String(id)) => Chord::parse(id).or(self.key),
            _ => self.key,
        }
    }
}

pub fn is_binding_id(id: &str) -> bool {
    id.split_once(':').is_some_and(|(_, rest)| rest.rsplit_once('#').is_some_and(|(_, n)| n.parse::<usize>().is_ok()))
}

const SHAPE: &str = "cada atalho é {\"command\": \"…\", \"key\": \"ctrl+alt+1\"}";

fn declares_key(raw_commands: Option<&Value>, command: &str) -> bool {
    raw_commands
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|c| c.get("id").and_then(Value::as_str) == Some(command) && c.get("key").is_some_and(Value::is_string))
}

pub(super) fn parse(
    raw: Option<&Value>,
    raw_commands: Option<&Value>,
    plugin_id: &str,
    commands: &[PluginCommand],
    linux: bool,
    warnings: &mut Vec<String>,
) -> Result<Vec<PluginKeybinding>, ManifestError> {
    let mut out: Vec<PluginKeybinding> = Vec::new();
    let push = |out: &mut Vec<PluginKeybinding>, command: &str, key: Option<Chord>, args: Option<Value>, title: Option<String>| {
        let index = out.iter().filter(|k| k.command == command).count();
        out.push(PluginKeybinding { plugin_id: plugin_id.to_owned(), command: command.to_owned(), key, args, title, index });
    };
    for c in commands {
        if declares_key(raw_commands, &c.id) {
            push(&mut out, &c.id, c.key, None, None);
        }
    }
    let items = match raw {
        None | Some(Value::Null) => return Ok(out),
        Some(Value::Array(items)) => items,
        Some(_) => return Err(ManifestError::new("\"contributes.keybindings\" é uma lista de atalhos")),
    };
    for raw in items {
        let Value::Object(b) = raw else { return Err(ManifestError::new(SHAPE)) };
        let (Some(Value::String(command)), Some(Value::String(key))) = (b.get("command"), b.get("key")) else {
            return Err(ManifestError::new(SHAPE));
        };
        if !commands.iter().any(|c| c.id == *command) {
            return Err(ManifestError::new(format!(
                "o atalho \"{key}\" aponta pro comando \"{command}\", que o manifesto não declara"
            )));
        }
        let chord = match Chord::parse(key).map(|c| c.for_host(linux)) {
            None => {
                warnings.push(format!("o atalho do comando \"{command}\" pede a tecla \"{key}\", que não dá pra ler — ficou sem"));
                None
            }
            Some(chord) => match chord.rejection(linux) {
                Some(why) => {
                    warnings.push(format!("o atalho do comando \"{command}\" pede {}: {why} — ficou sem", chord.label(linux)));
                    None
                }
                None => Some(chord),
            },
        };
        let args = b.get("args").filter(|a| !a.is_null()).cloned();
        let title = b.get("title").and_then(Value::as_str).map(str::trim).filter(|t| !t.is_empty()).map(str::to_owned);
        push(&mut out, command, chord, args, title);
    }
    Ok(out)
}
