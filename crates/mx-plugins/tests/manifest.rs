mod common;

use common::{base, fixtures, obj};
use mx_plugins::chord::{Chord, Key, KeyPress};
use mx_plugins::manifest::platform_key;
use mx_plugins::{CommandTarget, Permission, PluginManifest, SettingType};
use serde_json::{Value, json};

fn parse(v: Value) -> Result<PluginManifest, String> {
    PluginManifest::parse_for(&obj(v), true).map_err(|e| e.0)
}

fn parse_mac(v: Value) -> Result<PluginManifest, String> {
    PluginManifest::parse_for(&obj(v), false).map_err(|e| e.0)
}

fn error_of(v: Value) -> String {
    parse(v).expect_err("should be rejected")
}

#[test]
fn a_minimal_manifest_falls_back_to_the_id_for_the_name_and_has_no_process_nor_commands() {
    let m = parse(json!({"id": "meu.plugin", "version": "0.1.0"})).unwrap();
    assert_eq!(m.name, "meu.plugin");
    assert!(!m.has_process());
    assert!(m.commands.is_empty());
}

#[test]
fn bad_manifests_are_refused_with_the_verbatim_message() {
    assert_eq!(
        error_of(base(json!({"id": "Com Espaço"}))),
        "\"id\" só pode ter minúsculas, dígitos, ponto, hífen e sublinhado: \"Com Espaço\""
    );
    assert_eq!(
        error_of(base(json!({"permissions": ["root"]}))),
        "permissão desconhecida: \"root\" — as que existem são hooks, terminal.write, sessions.create, sessions.close, notifications, layout, terminal.read, app.control"
    );
    assert_eq!(
        error_of(base(json!({"maestria": 99}))),
        "o plugin pede a versão 99 da API e esta MaestrIA só conhece até a 1"
    );
    assert_eq!(
        error_of(base(json!({"maestria": "99.0.0"}))),
        format!("o plugin pede a MaestrIA 99.0.0 ou mais nova e esta é a {}: atualize a MaestrIA", mx_plugins::MAESTRIA_VERSION)
    );
    assert!(parse(base(json!({"maestria": mx_plugins::MAESTRIA_VERSION}))).is_ok());
    assert_eq!(error_of(base(json!({"main": 3}))), "\"main\" é uma lista: [\"node\", \"main.js\"]");
    let cmd = |c: Value| base(json!({"contributes": {"commands": [c]}}));
    assert_eq!(
        error_of(cmd(json!({"id": "a", "title": "A"}))),
        "o comando \"a\" não tem \"run\" nem \"send\", e o plugin não tem \"main\" pra atendê-lo"
    );
    assert_eq!(
        error_of(cmd(json!({"id": "a", "title": "A", "run": "ls", "send": "oi"}))),
        "o comando \"a\" tem \"run\" e \"send\" — escolha um"
    );
    assert_eq!(
        error_of(cmd(json!({"id": "a", "title": "A", "run": "ls", "in": "nuvem"}))),
        "o comando \"a\" tem \"in\": \"nuvem\" — vale \"terminal\" ou \"background\""
    );
    assert_eq!(error_of(cmd(json!({"id": null, "title": "A"}))), "comando com \"id\" inválido: null");
    assert_eq!(error_of(cmd(json!({"id": "a b", "title": "A"}))), "comando com \"id\" inválido: \"a b\"");
    assert_eq!(error_of(cmd(json!({"id": "a", "title": " "}))), "o comando \"a\" precisa de \"title\"");
    assert_eq!(error_of(cmd(json!(3))), "cada comando é um objeto");
    assert_eq!(error_of(json!({"version": "1"})), "\"id\" é obrigatório");
    assert_eq!(error_of(json!({"id": "x"})), "\"version\" é obrigatório");
}

#[test]
fn version_is_checked_last_so_a_bad_command_wins() {
    let m = json!({"id": "x", "contributes": {"commands": [{"id": "a", "title": "A"}]}});
    assert!(error_of(m).contains("não tem \"main\""));
}

#[test]
fn a_main_string_becomes_a_list_and_commands_get_their_targets_and_full_ids() {
    let m = parse(base(json!({
        "main": "bin/plugin",
        "contributes": {"commands": [
            {"id": "a", "title": "A"},
            {"id": "b", "title": "B", "run": "ls", "in": "background"},
            {"id": "c", "title": "C", "send": "revise"},
            {"id": "d", "title": "D", "run": "htop"}
        ]}
    })))
    .unwrap();
    assert_eq!(m.main, Some(vec!["bin/plugin".to_owned()]));
    let targets: Vec<CommandTarget> = m.commands.iter().map(|c| c.target).collect();
    assert_eq!(
        targets,
        [CommandTarget::Plugin, CommandTarget::Background, CommandTarget::Session, CommandTarget::Terminal]
    );
    assert_eq!(m.commands[0].full_id(), "x/a");
}

fn keyed() -> Value {
    base(json!({"contributes": {"commands": [
        {"id": "q", "title": "Q", "run": "ls", "key": "meta+q"},
        {"id": "g", "title": "G", "run": "ls", "key": "meta+alt+g"},
        {"id": "b", "title": "B", "run": "ls", "key": "banana+z+"}
    ]}}))
}

#[test]
fn on_macos_a_reserved_key_and_an_unparseable_key_become_warnings_and_the_command_keeps_no_key() {
    let m = parse_mac(keyed()).unwrap();
    assert_eq!(m.commands[0].key, None);
    let g = m.commands[1].key.unwrap();
    assert_eq!((g.key, g.meta, g.alt, g.control, g.shift), (Key::Char('g'), true, true, false, false));
    assert_eq!(m.commands[2].key, None);
    assert_eq!(m.warnings.len(), 2);
    assert!(m.warnings[0].contains("⌘Q"));
    assert_eq!(m.warnings[0], "o comando \"q\" pede ⌘Q: o macOS encerra o app com ⌘Q — ficou sem");
    assert_eq!(m.warnings[1], "o comando \"b\" pede a tecla \"banana+z+\", que não dá pra ler — ficou sem");
}

#[test]
fn on_linux_meta_becomes_ctrl_shift_so_meta_q_is_a_valid_key() {
    let m = parse(keyed()).unwrap();
    let q = m.commands[0].key.unwrap();
    assert_eq!((q.control, q.shift, q.meta), (true, true, false));
    assert_eq!(q.label(true), "Ctrl+Shift+Q");
    assert_eq!(m.warnings.len(), 1);
}

#[test]
fn a_manifest_meta_becomes_ctrl_shift_on_linux() {
    let host = Chord::parse("meta+alt+g").unwrap().for_host(true);
    assert_eq!((host.control, host.shift, host.alt, host.meta), (true, true, true, false));
    assert_eq!(host.label(true), "Ctrl+Shift+Alt+G");
    let plain = Chord::parse("ctrl+alt+g").unwrap();
    assert_eq!(plain.for_host(true), plain);
}

#[test]
fn chord_rejections_explain_why() {
    let why = |s: &str, linux| Chord::parse(s).unwrap().for_host(linux).rejection(linux);
    assert_eq!(why("alt+1", true), None);
    assert_eq!(why("meta+3", false), None);
    assert_eq!(
        why("g", true).unwrap(),
        "precisa de Ctrl ou Alt — sem modificador a tecla sumiria do terminal"
    );
    assert_eq!(why("f5", true), None);
    assert_eq!(why("ctrl+g", true).unwrap(), "o terminal manda Ctrl+G pro processo como código de controle");
    assert_eq!(why("ctrl+shift+c", true).unwrap(), "o painel copia a seleção com Ctrl+Shift+C");
    assert_eq!(why("ctrl+alt+left", true).unwrap(), "o desktop troca de área de trabalho com Ctrl+Alt+setas");
    assert_eq!(Chord::parse("ctrl+hyper+g"), None);
    assert_eq!(Chord::parse("ctrl+plus").unwrap().key, Key::Char('+'));
    assert_eq!(Chord::parse("alt+space").unwrap().label(true), "Alt+Space");
}

#[test]
fn a_side_mouse_button_is_a_chord_saved_by_its_number() {
    let m4 = Chord::parse("mouse4").unwrap();
    assert_eq!(m4.key, Key::Mouse(4));
    assert_eq!(m4.label(true), "Mouse 4");
    assert_eq!(Chord::parse("ctrl+mouse5").unwrap().label(true), "Ctrl+Mouse 5");
    assert_eq!(Chord::parse("ctrl+mouse5").unwrap().label(false), "⌃Mouse 5");
    for bad in ["mouse", "mouse0", "mouse33", "mouse04", "mousex"] {
        assert_eq!(Chord::parse(bad), None, "{bad}");
    }
}

#[test]
fn the_side_buttons_need_no_modifier_and_the_terminal_buttons_are_refused() {
    let why = |id: &str| Chord::parse(id).unwrap().rejection(true);
    assert_eq!(why("mouse4"), None);
    assert_eq!(why("mouse5"), None);
    assert_eq!(why("alt+mouse4"), None);
    for id in ["mouse1", "mouse2", "mouse3", "ctrl+mouse1"] {
        assert_eq!(why(id).unwrap(), "o clique esquerdo, o direito e o do meio são do terminal", "{id}");
    }
    assert_eq!(why("mouse6").unwrap(), "só o M4 e o M5 chegam ao app");
}

#[test]
fn a_mouse_chord_only_accepts_its_own_button_and_modifiers() {
    let press = |n: u8, control: bool| KeyPress {
        key: Key::Mouse(n),
        physical: None,
        meta: false,
        control,
        alt: false,
        shift: false,
    };
    let m4 = Chord::new(Key::Mouse(4));
    assert!(m4.accepts(&press(4, false)));
    assert!(!m4.accepts(&press(5, false)));
    assert!(!m4.accepts(&press(4, true)));
    assert!(!Chord::parse("4").unwrap().accepts(&press(4, false)));
}

fn dead_e(meta: bool, alt: bool) -> KeyPress {
    KeyPress { key: Key::Char('´'), physical: Some(0x08), meta, control: false, alt, shift: false }
}

#[test]
fn a_dead_key_matches_the_chord_by_physical_position_when_modifiers_match() {
    let chord = Chord { key: Key::Char('e'), meta: true, alt: true, control: false, shift: false, sup: false };
    assert!(!chord.accepts(&dead_e(true, true)));
    assert!(chord.hits(&dead_e(true, true)));
}

#[test]
fn the_physical_fallback_needs_exactly_the_same_modifiers() {
    let chord = Chord { key: Key::Char('e'), meta: true, alt: true, control: false, shift: false, sup: false };
    assert!(!chord.hits(&dead_e(true, false)));
}

#[test]
fn activation_rules_follow_the_declared_events() {
    let none = parse(base(json!({"main": ["node", "m.js"]}))).unwrap();
    assert!(none.activates_on("onStartup"));
    assert!(!none.activates_on("onHook:Stop"));
    let hook = parse(base(json!({"main": ["node", "m.js"], "activationEvents": ["onHook:Stop"]}))).unwrap();
    assert!(!hook.activates_on("onStartup"));
    assert!(hook.activates_on("onHook:Stop"));
    let star = parse(base(json!({"main": ["node"], "activationEvents": ["*"]}))).unwrap();
    assert!(star.activates_on("onSession"));
    let no_main = parse(base(json!({}))).unwrap();
    assert!(!no_main.activates_on("onStartup"));
}

#[test]
fn the_example_manifests_read_from_disk_without_warnings() {
    for name in ["tema-e-atalhos", "exemplo-completo"] {
        let m = PluginManifest::read(&fixtures().join(name)).unwrap();
        assert!(m.warnings.is_empty(), "{name}: {:?}", m.warnings);
    }
}

#[test]
fn reading_a_folder_reports_missing_bad_json_and_non_objects() {
    let tmp = tempfile::tempdir().unwrap();
    let e = PluginManifest::read(tmp.path()).unwrap_err().0;
    assert_eq!(e, "não tem maestria-plugin.json");
    std::fs::write(tmp.path().join("maestria-plugin.json"), "{oops").unwrap();
    let e = PluginManifest::read(tmp.path()).unwrap_err().0;
    assert!(e.starts_with("maestria-plugin.json não é um json válido: "));
    std::fs::write(tmp.path().join("maestria-plugin.json"), "[1]").unwrap();
    let e = PluginManifest::read(tmp.path()).unwrap_err().0;
    assert_eq!(e, "maestria-plugin.json precisa ser um objeto");
}

#[test]
fn unknown_contributes_keys_are_warnings_and_themes_may_be_plain_strings() {
    let m = parse(base(json!({"contributes": {"themes": ["t.json", {"path": "u.json"}], "menus": []}}))).unwrap();
    assert_eq!(m.themes, ["t.json", "u.json"]);
    assert_eq!(m.warnings, ["\"contributes.menus\" não existe nesta versão — ignorado"]);
    assert_eq!(error_of(base(json!({"contributes": {"themes": [3]}}))), "cada tema é {\"path\": \"themes/x.json\"}");
}

#[test]
fn the_sidebar_contribution_needs_a_bool_and_a_main() {
    let m = parse(base(json!({"main": ["node", "main.js"], "contributes": {"sidebar": true}}))).unwrap();
    assert!(m.sidebar);
    assert!(m.warnings.is_empty());
    assert_eq!(
        error_of(base(json!({"contributes": {"sidebar": true}}))),
        "\"contributes.sidebar\" precisa de \"main\" pra desenhar a aba"
    );
    assert_eq!(
        error_of(base(json!({"main": ["x"], "contributes": {"sidebar": "sim"}}))),
        "\"contributes.sidebar\" é true ou false"
    );
}

fn board(screen: Value) -> Value {
    base(json!({"main": ["true"], "contributes": {"screen": screen, "commands": [{"id": "quadro", "title": "wiboor: o quadro"}]}}))
}

#[test]
fn the_screen_is_true_or_an_object_with_a_declared_home() {
    let t = parse(board(json!(true))).unwrap();
    assert!(t.screen);
    assert_eq!(t.screen_home, None);
    let h = parse(board(json!({"home": "quadro"}))).unwrap();
    assert!(h.screen);
    assert_eq!(h.screen_home.as_deref(), Some("quadro"));
    assert!(!parse(board(Value::Null)).unwrap().screen);
}

#[test]
fn bad_screens_are_refused() {
    assert_eq!(
        error_of(board(json!({"home": "outro"}))),
        "\"contributes.screen.home\" aponta pro comando \"outro\", que o manifesto não declara"
    );
    assert_eq!(
        error_of(board(json!("sim"))),
        "\"contributes.screen\" é true ou um objeto com \"home\": {\"home\": \"quadro\"}"
    );
    assert_eq!(
        error_of(board(json!({}))),
        "\"contributes.screen\" é true ou um objeto com \"home\": {\"home\": \"quadro\"}"
    );
    let no_main = base(json!({"contributes": {"screen": true, "commands": [{"id": "q", "title": "Q", "run": "true"}]}}));
    assert_eq!(error_of(no_main), "\"contributes.screen\" precisa de \"main\" pra abrir as janelas");
}

fn tracker(suggestions: Value) -> Value {
    json!({"id": "tracker", "version": "1", "main": ["./plugin.sh"], "permissions": ["sessions.create"],
        "contributes": {"suggestions": suggestions}})
}

#[test]
fn the_suggestions_label_is_read_trimmed() {
    let m = parse(tracker(json!({"label": "criar a task no Wiboor"}))).unwrap();
    assert_eq!(m.suggestions.as_deref(), Some("criar a task no Wiboor"));
    assert!(m.warnings.is_empty());
    assert_eq!(parse(tracker(Value::Null)).unwrap().suggestions, None);
}

#[test]
fn suggestions_need_a_main_and_a_label() {
    let mut no_main = tracker(json!({"label": "x"}));
    no_main["main"] = Value::Null;
    assert_eq!(
        error_of(no_main),
        "\"contributes.suggestions\" precisa de \"main\": quem recebe a sugestão é o processo"
    );
    let shape = "\"contributes.suggestions\" é um objeto com \"label\": {\"label\": \"criar a task no …\"}";
    assert_eq!(error_of(tracker(json!(true))), shape);
    assert_eq!(error_of(tracker(json!({"label": " "}))), shape);
}

fn settings() -> Value {
    base(json!({"contributes": {"settings": [
        {"id": "colors.app", "type": "color", "default": "", "title": "log do app", "group": "cores"},
        {"id": "colors.error", "type": "color", "default": "red", "title": "erro", "group": "cores"},
        {"id": "max", "type": "number", "default": 5000},
        {"id": "modo", "type": "select", "options": ["a", "b"]},
        {"id": "ligado", "type": "boolean"}
    ]}}))
}

#[test]
fn settings_resolve_to_saved_then_default_then_type_empty() {
    let m = parse(settings()).unwrap();
    let kinds: Vec<SettingType> = m.settings.iter().map(|s| s.kind).collect();
    assert_eq!(
        kinds,
        [SettingType::Color, SettingType::Color, SettingType::Number, SettingType::Select, SettingType::Boolean]
    );
    let modo = &m.settings[3];
    assert_eq!(modo.resolve(None), json!("a"));
    assert_eq!(modo.resolve(Some(&json!("b"))), json!("b"));
    assert_eq!(modo.resolve(Some(&json!("z"))), json!("a"));
    assert_eq!(m.settings[2].resolve(Some(&json!("muito"))), json!(5000));
    assert_eq!(m.settings[4].resolve(None), json!(false));
    assert_eq!(m.settings[0].group.as_deref(), Some("cores"));
}

#[test]
fn a_folders_setting_resolves_to_a_list_of_roots_or_empty() {
    let m = parse(base(json!({"contributes": {"settings": [{"id": "salas", "type": "folders", "title": "as salas"}]}})))
        .unwrap();
    let salas = &m.settings[0];
    assert_eq!(salas.kind, SettingType::Folders);
    assert_eq!(salas.resolve(None), json!([]));
    assert_eq!(salas.resolve(Some(&json!(["/a", "/b"]))), json!(["/a", "/b"]));
    assert_eq!(salas.resolve(Some(&json!(["/a", 3]))), json!([]));
    assert_eq!(salas.resolve(Some(&json!("/a"))), json!([]));
}

#[test]
fn a_folders_setting_with_all_defaults_to_every_folder_and_keeps_an_empty_list() {
    let m = parse(base(json!({"contributes": {"settings": [
        {"id": "pastas", "type": "folders", "default": ["/a"], "all": " Todas as pastas "},
        {"id": "salas", "type": "folders", "all": ""},
        {"id": "nome", "type": "string", "all": "Todas"}
    ]}})))
    .unwrap();
    let pastas = &m.settings[0];
    assert_eq!(pastas.all.as_deref(), Some("Todas as pastas"));
    assert_eq!(pastas.default, Value::Null);
    assert_eq!(pastas.resolve(None), Value::Null);
    assert_eq!(pastas.resolve(Some(&json!([]))), json!([]));
    assert_eq!(pastas.resolve(Some(&json!(["/b"]))), json!(["/b"]));
    assert_eq!(pastas.resolve(Some(&json!("/b"))), Value::Null);
    assert_eq!(m.settings[1].all, None);
    assert_eq!(m.settings[1].resolve(None), json!([]));
    assert_eq!(m.settings[2].all, None);
}

#[test]
fn the_sessions_close_permission_is_known_and_labelled() {
    let m = parse(base(json!({"permissions": ["sessions.close"]}))).unwrap();
    assert!(m.allows(Permission::SessionsClose));
    assert_eq!(Permission::SessionsClose.label(), "encerrar sessões do Claude quando você pedir");
    let ids: Vec<&str> = Permission::ALL.iter().map(|p| p.id()).collect();
    assert_eq!(
        ids,
        ["hooks", "terminal.write", "sessions.create", "sessions.close", "notifications", "layout", "terminal.read", "app.control"]
    );
}

#[test]
fn bad_settings_are_refused() {
    let one = |s: Value| base(json!({"contributes": {"settings": [s]}}));
    assert_eq!(
        error_of(one(json!({"id": "s", "type": "select"}))),
        "a configuração \"s\" é select e não tem \"options\""
    );
    assert_eq!(
        error_of(one(json!({"id": "s", "type": "cor"}))),
        "a configuração \"s\" tem \"type\": \"cor\" — vale string, number, boolean, color, select, folders"
    );
    assert_eq!(error_of(one(json!({"type": "string"}))), "cada configuração precisa de \"id\"");
    assert_eq!(error_of(one(json!(1))), "cada configuração é um objeto");
    assert_eq!(
        error_of(one(json!({"id": "s", "type": "select", "options": [1]}))),
        "a opção de \"s\" é um texto ou {\"value\", \"label\"}"
    );
    let twice = base(json!({"contributes": {"settings": [{"id": "a"}, {"id": "a"}]}}));
    assert_eq!(error_of(twice), "configuração repetida: \"a\"");
}

#[test]
fn author_may_be_a_string_or_an_object_with_name() {
    assert_eq!(parse(base(json!({"author": "ana"}))).unwrap().author, "ana");
    assert_eq!(parse(base(json!({"author": {"name": "bia"}}))).unwrap().author, "bia");
    assert_eq!(parse(base(json!({"author": 3}))).unwrap().author, "");
}

#[test]
fn short_titles_drop_the_plugin_name_prefix() {
    let m = parse(base(json!({"name": "Flutter", "contributes": {"commands": [
        {"id": "reload", "title": "flutter: hot reload", "run": "x"},
        {"id": "outro", "title": "git: outro prefixo", "run": "x"}
    ]}})))
    .unwrap();
    assert_eq!(m.commands[0].short_title(&m.name), "hot reload");
    assert_eq!(m.commands[1].short_title(&m.name), "git: outro prefixo");
}

fn design(tools: Value) -> Value {
    json!({"id": "maestria.design", "version": "1", "main": ["node", "main.js"],
        "contributes": {"tools": tools}})
}

fn tool(name: &str) -> Value {
    json!({"name": name, "description": "abre o canvas",
        "inputSchema": {"type": "object", "properties": {"dir": {"type": "string"}}}})
}

#[test]
fn tools_keep_name_description_and_schema() {
    let m = parse(design(json!([tool("design_open"), tool("design_shot")]))).unwrap();
    assert!(m.warnings.is_empty());
    let names: Vec<&str> = m.tools.iter().map(|t| t.name.as_str()).collect();
    assert_eq!(names, ["design_open", "design_shot"]);
    assert_eq!(m.tools[0].description, "abre o canvas");
    assert_eq!(
        m.tools[0].input_schema,
        json!({"type": "object", "properties": {"dir": {"type": "string"}}})
    );
    assert!(parse(base(json!({}))).unwrap().tools.is_empty());
}

#[test]
fn tools_need_a_main() {
    let mut no_main = design(json!([tool("design_open")]));
    no_main["main"] = Value::Null;
    assert_eq!(
        error_of(no_main),
        "\"contributes.tools\" precisa de \"main\": quem responde a ferramenta é o processo"
    );
}

#[test]
fn a_tool_name_starts_with_the_last_segment_of_the_plugin_id() {
    assert_eq!(
        error_of(design(json!([tool("open")]))),
        "a ferramenta \"open\" tem que começar com \"design_\""
    );
    assert_eq!(
        error_of(design(json!([tool("designopen")]))),
        "a ferramenta \"designopen\" tem que começar com \"design_\""
    );
}

#[test]
fn a_hyphen_in_the_plugin_id_becomes_an_underscore_in_the_tool_prefix() {
    let vmm = |tools: Value| {
        json!({"id": "maestria.vm-manager", "version": "1", "main": ["node", "main.js"],
            "contributes": {"tools": tools}})
    };
    let m = parse(vmm(json!([tool("vm_manager_list")]))).unwrap();
    assert_eq!(m.tools[0].name, "vm_manager_list");
    assert_eq!(
        error_of(vmm(json!([tool("vm_list")]))),
        "a ferramenta \"vm_list\" tem que começar com \"vm_manager_\""
    );
}

#[test]
fn bad_tools_are_refused_with_the_verbatim_message() {
    let bad_name = "nome de ferramenta inválido: \"Design_Open\" — minúsculas, dígitos e sublinhado, começando por letra, até 48 caracteres";
    assert_eq!(error_of(design(json!([tool("Design_Open")]))), bad_name);
    let long = format!("design_{}", "a".repeat(42));
    assert!(error_of(design(json!([tool(&long)]))).starts_with("nome de ferramenta inválido:"));
    assert!(parse(design(json!([tool(&long[..48])]))).is_ok());
    assert_eq!(
        error_of(design(json!([tool("design_open"), tool("design_open")]))),
        "ferramenta repetida: \"design_open\""
    );
    let schema = "a ferramenta \"design_open\" precisa de \"inputSchema\" com \"type\": \"object\"";
    assert_eq!(error_of(design(json!([{"name": "design_open"}]))), schema);
    assert_eq!(error_of(design(json!([{"name": "design_open", "inputSchema": {"type": "string"}}]))), schema);
    assert_eq!(error_of(design(json!([{"name": "design_open", "inputSchema": []}]))), schema);
    let shape = "\"contributes.tools\" é uma lista: [{\"name\": \"x_abrir\", \"description\": \"…\", \"inputSchema\": {\"type\": \"object\"}}]";
    assert_eq!(error_of(design(json!({"name": "design_open"}))), shape);
    assert_eq!(error_of(design(json!(["design_open"]))), shape);
}

#[test]
fn the_maestria_tools_cannot_be_redeclared() {
    for reserved in ["suggest_task", "dismiss_task"] {
        let m = json!({"id": reserved.split('_').next().unwrap(), "version": "1", "main": ["x"],
            "contributes": {"tools": [tool(reserved)]}});
        assert_eq!(
            error_of(m),
            format!("\"{reserved}\" é uma ferramenta da MaestrIA — escolha outro nome")
        );
    }
}

#[test]
fn main_object_picks_the_platform() {
    let key = platform_key();
    let mut main = serde_json::Map::new();
    main.insert(key, json!(["bin/x"]));
    main.insert("default".into(), json!(["node", "main.js"]));
    let m = parse(base(json!({"main": main}))).unwrap();
    assert_eq!(m.main, Some(vec!["bin/x".to_owned()]));

    let m = parse(base(json!({"main": {"default": ["node", "main.js"]}}))).unwrap();
    assert_eq!(m.main, Some(vec!["node".to_owned(), "main.js".to_owned()]));

    assert_eq!(
        error_of(base(json!({"main": {"nowhere-x64": ["bin/x"]}}))),
        "o plugin não tem binário para este sistema"
    );
}

#[test]
fn platform_key_is_os_dash_arch() {
    let key = platform_key();
    let (os, arch) = key.split_once('-').unwrap();
    assert!(["linux", "darwin", "windows"].contains(&os));
    assert!(["x64", "arm64"].contains(&arch));
}

#[test]
fn main_list_still_works() {
    let m = parse(base(json!({"main": ["node", "main.js"]}))).unwrap();
    assert_eq!(m.main, Some(vec!["node".to_owned(), "main.js".to_owned()]));
}

#[test]
fn tool_ask_flag() {
    let mut asking = tool("design_open");
    asking["ask"] = json!(true);
    let m = parse(design(json!([asking, tool("design_shot")]))).unwrap();
    assert!(m.tools[0].ask);
    assert!(!m.tools[1].ask);
}

#[test]
fn new_permissions_parse() {
    let m = parse(base(json!({"permissions": ["layout", "terminal.read", "app.control"]}))).unwrap();
    assert!(m.allows(Permission::Layout));
    assert!(m.allows(Permission::TerminalRead));
    assert!(m.allows(Permission::AppControl));
}

#[test]
fn super_is_not_rewritten_on_linux() {
    let linux = Chord::parse("super+1").unwrap().for_host(true);
    assert!(linux.sup && !linux.meta && !linux.control && !linux.shift);
    assert_eq!(linux.label(true), "Super+1");
    assert_eq!(linux.rejection(true), None);
    let super_1 = KeyPress { key: Key::Char('1'), physical: None, meta: true, control: false, alt: false, shift: false };
    assert!(linux.hits(&super_1));
    assert!(!Chord::parse("meta+1").unwrap().for_host(true).hits(&super_1));
    let mac = Chord::parse("super+1").unwrap().for_host(false);
    assert_eq!(mac, Chord::parse("meta+1").unwrap());
    assert_eq!(mac.label(false), "⌘1");
}

#[test]
fn abnt2_shift_digit_hits_by_physical_key() {
    let shift_1 = KeyPress { key: Key::Char('!'), physical: Some(0x1e), meta: false, control: true, alt: true, shift: true };
    assert!(Chord::parse("ctrl+alt+shift+1").unwrap().hits(&shift_1));
    assert!(!Chord::parse("ctrl+alt+1").unwrap().hits(&shift_1));
}

fn bound(keybindings: Value) -> Value {
    base(json!({"main": ["node", "m.js"], "contributes": {
        "commands": [
            {"id": "next", "title": "Próximo", "key": "ctrl+alt+pagedown"},
            {"id": "goto", "title": "Ir"}
        ],
        "keybindings": keybindings
    }}))
}

#[test]
fn keybindings_carry_args_and_title_and_number_their_ids_per_command() {
    let m = parse(bound(json!([
        {"command": "goto", "key": "ctrl+alt+1", "args": {"n": 1}},
        {"command": "goto", "key": "super+2", "args": {"n": 2}, "title": "Ir pro 2"},
        {"command": "next", "key": "ctrl+alt+n"}
    ])))
    .unwrap();
    let ids: Vec<String> = m.keybindings.iter().map(|k| k.binding_id()).collect();
    assert_eq!(ids, ["x:next#0", "x:goto#0", "x:goto#1", "x:next#1"]);
    assert_eq!(m.keybindings[0].args, None);
    assert_eq!(m.keybindings[0].key, Chord::parse("ctrl+alt+pagedown"));
    assert_eq!(m.keybindings[1].args, Some(json!({"n": 1})));
    assert_eq!(m.keybindings[1].full_command(), "x/goto");
    assert_eq!(m.keybindings[2].title.as_deref(), Some("Ir pro 2"));
    assert!(m.keybindings[2].key.unwrap().sup);
    assert_eq!(m.commands[0].key, Some(Chord::parse("ctrl+alt+pagedown").unwrap()));
    assert!(m.warnings.is_empty(), "{:?}", m.warnings);
}

#[test]
fn keybinding_to_unknown_command_is_an_error() {
    assert_eq!(
        error_of(bound(json!([{"command": "voar", "key": "ctrl+alt+1"}]))),
        "o atalho \"ctrl+alt+1\" aponta pro comando \"voar\", que o manifesto não declara"
    );
    assert_eq!(
        error_of(bound(json!([{"key": "ctrl+alt+1"}]))),
        "cada atalho é {\"command\": \"…\", \"key\": \"ctrl+alt+1\"}"
    );
    assert_eq!(error_of(bound(json!({"command": "goto"}))), "\"contributes.keybindings\" é uma lista de atalhos");
}

#[test]
fn an_unusable_keybinding_key_becomes_a_warning_and_the_binding_stays_without_a_key() {
    let m = parse(bound(json!([
        {"command": "goto", "key": "ctrl+alt+left", "args": {"n": 1}},
        {"command": "goto", "key": "banana+"}
    ])))
    .unwrap();
    let goto: Vec<_> = m.keybindings.iter().filter(|k| k.command == "goto").map(|k| (k.binding_id(), k.key)).collect();
    assert_eq!(goto, [("x:goto#0".to_owned(), None), ("x:goto#1".to_owned(), None)]);
    assert_eq!(m.keybindings[1].args, Some(json!({"n": 1})));
    assert_eq!(
        m.warnings,
        [
            "o atalho do comando \"goto\" pede Ctrl+Alt+←: o desktop troca de área de trabalho com Ctrl+Alt+setas — ficou sem",
            "o atalho do comando \"goto\" pede a tecla \"banana+\", que não dá pra ler — ficou sem",
        ]
    );
}

#[test]
fn the_desktops_manifest_parses_with_its_21_keybindings() {
    let text = std::fs::read_to_string(fixtures().join("desktops.json")).unwrap();
    let mut v: Value = serde_json::from_str(&text).unwrap();
    v["maestria"] = json!(mx_plugins::MAESTRIA_VERSION);
    let m = parse(v).unwrap();
    assert_eq!(m.keybindings.len(), 21);
    assert!(m.warnings.is_empty(), "{:?}", m.warnings);
    let send_5 = m.keybindings.iter().find(|k| k.binding_id() == "maestria.desktops:send#4").unwrap();
    assert_eq!(send_5.args, Some(json!({"n": 5})));
    assert_eq!(send_5.key.unwrap().label(true), "Ctrl+Shift+Alt+5");
    let last = m.keybindings.last().unwrap();
    assert_eq!((last.command.as_str(), last.key.map(|k| k.key), last.args.clone()), ("last", Some(Key::Char('`')), None));
}

#[test]
fn a_rejected_key_keeps_the_ids_of_the_later_bindings() {
    let m = parse(base(json!({"main": ["node", "m.js"], "contributes": {
        "commands": [{"id": "goto", "title": "Ir", "key": "ctrl+alt+left"}],
        "keybindings": [
            {"command": "goto", "key": "ctrl+shift+c", "args": {"n": 1}},
            {"command": "goto", "key": "ctrl+alt+2", "args": {"n": 2}}
        ]
    }})))
    .unwrap();
    let ids: Vec<(String, Option<Chord>, Option<Value>)> =
        m.keybindings.iter().map(|k| (k.binding_id(), k.key, k.args.clone())).collect();
    assert_eq!(
        ids,
        [
            ("x:goto#0".to_owned(), None, None),
            ("x:goto#1".to_owned(), None, Some(json!({"n": 1}))),
            ("x:goto#2".to_owned(), Chord::parse("ctrl+alt+2"), Some(json!({"n": 2}))),
        ]
    );
    assert_eq!(m.warnings.len(), 2);
}

#[test]
fn manifest_reads_instructions() {
    let with = |v: Value| parse(base(json!({"contributes": {"instructions": v}})));
    assert_eq!(with(json!("  use shells \n")).unwrap().instructions.as_deref(), Some("use shells"));
    assert_eq!(parse(base(json!({}))).unwrap().instructions, None);
    assert_eq!(with(json!("a".repeat(1500))).unwrap().instructions.map(|t| t.len()), Some(1500));
    assert_eq!(
        with(json!("a".repeat(1501))).unwrap_err(),
        "\"contributes.instructions\" passa de 1500 caracteres"
    );
    assert_eq!(with(json!(7)).unwrap_err(), "\"contributes.instructions\" é um texto");
}
