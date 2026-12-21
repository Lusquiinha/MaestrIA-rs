pub const MARK_COMMANDS: &str = concat!(
    r#" [ -n "$__mx_marks" ] || { __mx_marks=1; if [ -n "$ZSH_VERSION" ]; then "#,
    r#"__mx_c(){ printf '\033]133;C\007'; }; __mx_d(){ printf '\033]133;D;%s\007' "$?"; }; "#,
    r#"preexec_functions+=(__mx_c); precmd_functions=(__mx_d $precmd_functions); "#,
    r#"else PS0=$'\e]133;C\a'"$PS0"; PROMPT_COMMAND='printf "\033]133;D;%s\007" "$?"'"${PROMPT_COMMAND:+;$PROMPT_COMMAND}"; fi; }"#,
);
