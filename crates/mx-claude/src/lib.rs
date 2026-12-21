#![forbid(unsafe_code)]

pub mod context;
pub mod docs;
pub mod launch;
pub mod markdown;
pub mod mcp;
pub mod server;
pub mod setup;
pub mod sh;
pub mod usage;
pub mod watch;

pub use context::{ChipLevel, ContextUsage, format_tokens};
pub use launch::{ClaudeLaunch, mcp_config_for, settings_for, settings_with_tools, user_status_line};
pub use server::{
    HookServer, STATUS_LINE_SCRIPT, ServerEvent, launch_file, past_ports_file, port_file, prune_launch_files,
    status_line_file,
};
pub use sh::sh_quote;
pub use watch::{NoWatches, WatchOutcomes, new_watch_id, watch_url};
