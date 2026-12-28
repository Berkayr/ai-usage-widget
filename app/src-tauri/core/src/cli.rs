//! The `quotacore` command line: its commands, options and exit codes.
use crate::collector::Error;
use crate::commands::{self, Exit, Outcome, say};
use crate::config::HISTORY_PROVIDERS;
use crate::options::{Args, Opt, Stop, Takes, flag, mistake, opt, parse};
use crate::paths::describe_error;
use crate::providers::refresh_gemini;
use crate::statusline::{self, run_statusline};
use crate::{queue, quote};

struct Command {
    name: &'static str,
    words: &'static str,
    help: &'static str,
    options: &'static [Opt],
    run: fn(&Args) -> Outcome,
}

const CHAIN_COMMAND: Opt =
    Opt { name: "--chain-cmd", takes: Takes::Text, group: 9, help: "JSON array of executable and arguments (no shell)" };
const CHAIN_ALIAS: Opt = Opt { name: "--chain", takes: Takes::Text, group: 0, help: "" };
const CHAIN_SHELL: Opt =
    Opt { name: "--chain-shell", takes: Takes::Text, group: 9, help: "explicit trusted shell command; receives raw hook input" };

static COMMANDS: &[Command] = &[
    Command {
        name: "bar",
        words: "",
        help: "read the shared snapshot for a desktop panel",
        run: commands::run_bar,
        options: &[
            opt("--format", Takes::Choice(&["plain", "waybar", "polybar", "i3blocks", "json"]), "output format"),
            opt("--providers", Takes::Text, "comma-separated IDs; defaults to all OK/STALE providers"),
            opt("--window", Takes::Choice(&["session", "weekly", "both"]), "quota window to show"),
        ],
    },
    Command {
        name: "statusline",
        words: "",
        help: "render a local Claude Code status line",
        run: commands::run_status_line,
        options: &[
            opt("--preset", Takes::Choice(&["compact", "full", "two-line"]), "segments to show"),
            opt("--segments", Takes::Text, "comma-separated segment IDs"),
            flag("--no-color", 0, "plain text"),
            flag("--ascii", 0, "ASCII separators"),
            opt("--width", Takes::Number, "maximum columns, except for chained output (defaults to COLUMNS)"),
            CHAIN_COMMAND,
            CHAIN_ALIAS,
            CHAIN_SHELL,
        ],
    },
    Command {
        name: "status",
        words: "",
        help: "read quota status from the shared snapshot",
        run: commands::run_status,
        options: &[
            flag("--line", 1, "one line (default)"),
            flag("--json", 1, "every quota window as JSON"),
            flag("--panel", 1, "show every visible limit with a usage bar"),
            opt("--watch", Takes::NumberOr(5), "keep the panel open and redraw it (default: every 5 seconds)"),
            flag("--no-color", 0, "panel without ANSI color"),
            flag("--ascii", 0, "panel with ASCII bars and separators"),
            opt("--width", Takes::Number, "panel width in columns (defaults to the terminal)"),
        ],
    },
    Command {
        name: "quote",
        words: "",
        help: "explicitly request daily Wikiquote cards",
        run: commands::run_quote,
        options: &[opt("--mode", Takes::Choice(&quote::MODES), "which cards to choose"), flag("--json", 0, "print JSON")],
    },
    Command {
        name: "snapshot",
        words: "",
        help: "collect once and print the snapshot",
        run: commands::run_snapshot,
        options: &[],
    },
    Command {
        name: "history",
        words: "",
        help: "summarize token history or read saved quota history",
        run: commands::run_history,
        options: &[
            flag("--json", 0, "return local token history as JSON"),
            opt("--provider", Takes::Provider, "filter quota history or select a token log"),
            flag("--summary", 1, "return provider quota summaries as JSON"),
            Opt { name: "--export", takes: Takes::Choice(&["csv", "json"]), group: 1, help: "export saved daily quota peaks" },
            opt("--days", Takes::Number, "export the last N local days (1–180)"),
            opt("--out", Takes::Text, "save an export to this path instead of stdout"),
        ],
    },
    Command {
        name: "write",
        words: "",
        help: "collect once and store the shared snapshot",
        run: commands::run_write,
        options: &[flag("--print", 0, "also print the written snapshot as JSON"), flag("--notification-batch", 0, "")],
    },
    Command {
        name: "notify",
        words: "",
        help: "test or inspect quota notifications",
        run: commands::run_notify,
        options: &[
            flag("--test", 1, "send a clearly labelled test notification"),
            flag("--dry-run", 1, "print eligible events without sending them"),
            flag("--deliver", 1, ""),
            flag("--webhook-status", 1, ""),
            flag("--set-webhook", 1, ""),
            flag("--clear-webhook", 1, ""),
            flag("--desktop-only", 0, ""),
            flag("--report", 0, ""),
        ],
    },
    Command { name: "detect", words: "", help: "list providers found on this computer", run: commands::run_detect, options: &[] },
    Command {
        name: "doctor",
        words: "",
        help: "show provider states and program paths",
        run: commands::run_doctor,
        options: &[flag("--live", 0, "contact the enabled providers")],
    },
    Command { name: "init", words: "", help: "choose providers before first collection", run: commands::run_init, options: &[] },
    Command {
        name: "local-history",
        words: "on|off",
        help: "allow or stop reading local session logs",
        run: commands::run_local_history,
        options: &[opt("--provider", Takes::Choice(&HISTORY_PROVIDERS), "session logs to read")],
    },
    Command {
        name: "reset-grants",
        words: "on|off",
        help: "opt in or out of reading Claude limit reset grants",
        run: commands::run_reset_grants,
        options: &[],
    },
    Command {
        name: "provider-config",
        words: "",
        help: "show consent status without reading credentials",
        run: commands::run_provider_config,
        options: &[],
    },
    Command {
        name: "configure",
        words: "[provider ...]",
        help: "explicitly enable the selected providers",
        run: commands::run_configure,
        options: &[],
    },
    Command {
        name: "refresh-gemini",
        words: "",
        help: "read Gemini quota with agy",
        run: |_| Ok(refresh_gemini()),
        options: &[],
    },
    Command {
        name: "key",
        words: "set|clear provider",
        help: "store or remove an API key",
        run: commands::run_key,
        options: &[],
    },
    Command {
        name: "daemon",
        words: "",
        help: "keep collecting in the foreground",
        run: commands::run_daemon,
        options: &[opt("--interval", Takes::Number, "seconds between collections")],
    },
    Command {
        name: "hook",
        words: "claude|agy",
        help: "store the quota readings a CLI passes along",
        run: commands::run_hook_command,
        options: &[CHAIN_COMMAND, CHAIN_ALIAS, CHAIN_SHELL],
    },
    Command {
        name: "pace",
        words: "",
        help: "compare usage with the elapsed time",
        run: commands::run_pace,
        options: &[
            flag("--json", 1, "print JSON"),
            flag("--line", 1, "print one line"),
            Opt {
                name: "--from-file",
                takes: Takes::Text,
                group: 2,
                help: "evaluate a saved snapshot without writing pace history or state",
            },
            flag("--purge", 2, "delete pace history, state and stored quota history without collecting"),
            flag("--no-log", 0, "for live collection, skip history appends; still update pace state"),
        ],
    },
    Command {
        name: "queue add",
        words: "-- COMMAND [ARG ...]",
        help: "add a command that waits for quota",
        run: commands::run_queue_add,
        options: &[
            opt("--provider", Takes::Choice(&queue::PROVIDERS), "whose quota to wait for"),
            opt("--when", Takes::Text, "reset or percent<N"),
        ],
    },
    Command {
        name: "queue list",
        words: "",
        help: "show jobs and estimated eligibility",
        run: commands::run_queue_list,
        options: &[flag("--summary", 0, "omit command arguments and directories")],
    },
    Command {
        name: "queue remove",
        words: "id",
        help: "remove a pending or finished job",
        run: commands::run_queue_remove,
        options: &[],
    },
    Command {
        name: "queue run-due",
        words: "",
        help: "run eligible jobs using the saved snapshot",
        options: &[],
        run: |_| commands::queue_result(queue::run_due()),
    },
    // Internal: started by the collector.
    Command { name: "service-status", words: "[host ...]", help: "", run: commands::run_service_status, options: &[] },
];

/// How many words a command accepts.
fn word_range(command: &Command) -> std::ops::RangeInclusive<usize> {
    match command.words {
        "" => 0..=0,
        words if words.contains("...") => 0..=usize::MAX,
        words => {
            let count = words.split(' ').count();
            count..=count
        }
    }
}

fn dispatch(command: &Command, arguments: &[String]) -> Outcome {
    let args = parse(command.options, arguments, command.name == "queue add")?;
    let words = word_range(command);
    if args.words.len() < *words.start() {
        return Ok(mistake(format!("the following arguments are required: {}", command.words))?);
    }
    if args.words.len() > *words.end() {
        return Ok(mistake(format!("unrecognized arguments: {}", args.words[*words.end()..].join(" ")))?);
    }
    (command.run)(&args)
}

fn option_help(option: &Opt) -> String {
    let value = match option.takes {
        Takes::Nothing => String::new(),
        Takes::Choice(choices) => format!(" {{{}}}", choices.join(",")),
        Takes::NumberOr(_) => " [N]".into(),
        Takes::Number => " N".into(),
        Takes::Text | Takes::Provider => " VALUE".into(),
    };
    format!("  {}{value}\n      {}\n", option.name, option.help)
}

fn command_help(command: &Command) -> String {
    let options: String = command.options.iter().filter(|option| !option.help.is_empty()).map(option_help).collect();
    let words = if command.words.is_empty() { String::new() } else { format!(" {}", command.words) };
    format!("usage: quotacore {} [options]{words}\n\n{}\n\noptions:\n{options}  -h, --help", command.name, command.help)
}

fn overview() -> String {
    let shown = COMMANDS.iter().filter(|command| !command.help.is_empty());
    let commands: Vec<String> = shown.map(|command| format!("  {:16} {}", command.name, command.help)).collect();
    format!("usage: quotacore [-h] [--version] command ...\n\ncommands:\n{}", commands.join("\n"))
}

fn find_command(arguments: &[String]) -> Result<(&'static Command, &[String]), Exit> {
    let Some((name, rest)) = arguments.split_first() else {
        return Ok(mistake("the following arguments are required: command")?);
    };
    match name.as_str() {
        "-h" | "--help" => {
            say(&overview())?;
            return Err(Exit::Code(0));
        }
        "--version" => {
            say(crate::VERSION)?;
            return Err(Exit::Code(0));
        }
        _ => {}
    }
    let (name, rest) = match rest.split_first() {
        Some((action, rest)) if name == "queue" => (format!("queue {action}"), rest),
        _ => (name.clone(), rest),
    };
    match COMMANDS.iter().find(|command| command.name == name) {
        Some(command) => Ok((command, rest)),
        None => Ok(mistake(format!("argument command: invalid choice: '{name}'"))?),
    }
}

fn run(arguments: &[String]) -> Outcome {
    // Claude Code refreshes the default invocation frequently.
    if arguments == ["statusline"] {
        return Ok(run_statusline(None, &statusline::Options::default()));
    }
    let (command, rest) = find_command(arguments)?;
    match dispatch(command, rest) {
        Err(Exit::Stop(Stop::Help)) => say(&command_help(command)),
        Err(Exit::Stop(Stop::Mistake(message))) => {
            let usage = command_help(command);
            eprintln!("{}\nquotacore {}: error: {message}", usage.lines().next().unwrap_or_default(), command.name);
            Ok(2)
        }
        result => result,
    }
}

/// Run a command inside this process; returns its exit code and what it printed.
pub fn embed(arguments: &[String], input: Vec<u8>) -> (i32, Vec<u8>) {
    crate::console::embed(input, || main(arguments))
}

/// Run a command and return the exit code.
pub fn main(arguments: &[String]) -> i32 {
    match run(arguments) {
        Ok(code) | Err(Exit::Code(code)) => code,
        Err(Exit::Failure(Error::Settings(error))) => {
            eprintln!("{error}");
            3
        }
        Err(Exit::Failure(Error::Io(error))) => {
            eprintln!("quotacore: {}", describe_error(&error, None));
            1
        }
        Err(Exit::Stop(Stop::Mistake(message))) => {
            eprintln!("usage: quotacore [-h] [--version] command ...\nquotacore: error: {message}");
            2
        }
        Err(Exit::Stop(Stop::Help)) => 0,
    }
}
