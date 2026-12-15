use std::io::{self, IsTerminal, Read};
use std::path::PathBuf;

use clap::{Args, CommandFactory, Parser, Subcommand};
use dcx::{
    AnyResult, completion, feed, git, jwt, prompt, qr, skill, sort_file, ssh, uniq_any_order,
};
use size::Size;

/// 文本处理、Git 仓库维护与 Coding Agent 辅助工具集。
#[derive(Debug, Parser)]
#[command(
    about = "Tools for text processing, Git maintenance, and Coding Agents",
    version,
    long_version = concat!(
        env!("CARGO_PKG_VERSION"),
        "\nCommit: ", env!("DCX_BUILD_COMMIT"),
        "\nDirty: ", env!("DCX_BUILD_DIRTY"),
        "\nBuild time: ", env!("DCX_BUILD_TIME"),
    ),
    arg_required_else_help = true
)]
struct Command {
    /// 安装动态 shell 补全注册脚本
    #[arg(
        long,
        value_enum,
        value_name = "SHELL",
        help = "Install dynamic shell completion for bash, fish, or zsh"
    )]
    install_completion: Option<completion::CompletionShell>,
    #[command(subcommand)]
    subcommand: Option<Commands>,
}

#[derive(Debug, Subcommand)]
enum Commands {
    #[command(about = "Set up an asynchronous Fish prompt")]
    Prompt {
        #[command(subcommand)]
        subcommand: prompt::Command,
    },
    /// 从文本或 stdin 生成二维码。
    #[command(about = "Generate a QR code from text or standard input")]
    Qr {
        #[arg(
            required_unless_present = "stdin",
            conflicts_with = "stdin",
            help = "Text to encode"
        )]
        text: Option<String>,
        #[arg(long, help = "Read text from standard input")]
        stdin: bool,
        #[arg(
            short,
            long,
            value_name = "FILE",
            help = "Save as PNG or SVG (selected by file extension)"
        )]
        output: Option<PathBuf>,
    },
    /// 从 SSH 私钥提取公钥。
    #[command(about = "Extract public keys from OpenSSH private keys")]
    Ssh {
        #[command(subcommand)]
        subcommand: SshCommands,
    },
    /// 在交互式 TUI 中阅读 RSS 或 Atom 文件。
    #[command(about = "Read an RSS or Atom feed in an interactive TUI")]
    Feed {
        /// 订阅文件；使用 - 时从 stdin 读取
        #[arg(help = "Feed file, or - to read from standard input")]
        path: PathBuf,
    },
    /// 原地排序 UTF-8 文本文件。
    #[command(about = "Sort a UTF-8 text file in place")]
    Sort {
        /// 要原地排序的文件
        #[arg(help = "The file to sort in place")]
        path: PathBuf,
        /// 允许在内存中排序的最大文件大小
        #[arg(
            long,
            default_value = "1GB",
            help = "Maximum file size to sort in memory"
        )]
        size_limit: Size,
        /// 只保留唯一行
        #[arg(short, long, help = "Keep only unique lines")]
        uniq: bool,
        /// 移除行首和行尾空白
        #[arg(short, long, help = "Trim leading and trailing whitespace")]
        trim_whitespace: bool,
    },
    /// 无需预先排序即可对输入行去重或计数。
    #[command(about = "Deduplicate or count input lines without sorting first")]
    Uniq {
        /// 在每行前输出出现次数
        #[arg(short, long, help = "Prefix each line with its occurrence count")]
        count: bool,
    },
    /// 管理 Git 仓库。
    #[command(about = "Manage Git repositories")]
    Git {
        #[command(subcommand)]
        subcommand: GitCommands,
    },
    /// 查看 JSON Web Token 的内容。
    #[command(about = "Inspect JSON Web Tokens")]
    Jwt {
        #[command(subcommand)]
        subcommand: JwtCommands,
    },
    /// 管理 dcx 自带的 Agent skill。
    #[command(about = "Manage the bundled dcx Agent skill")]
    Skill {
        #[command(subcommand)]
        subcommand: SkillCommands,
    },
}

#[derive(Debug, Subcommand)]
enum GitCommands {
    /// 管理本地 branch。
    #[command(about = "Manage local branches")]
    Branch {
        #[command(subcommand)]
        subcommand: BranchCommands,
    },
    /// 管理 linked worktree。
    #[command(about = "Manage linked worktrees")]
    Worktree {
        #[command(subcommand)]
        subcommand: WorktreeCommands,
    },
}

#[derive(Debug, Subcommand)]
enum BranchCommands {
    /// 在交互式 TUI 中审计并批量删除本地 branch。
    #[command(about = "Audit and delete local branches in an interactive TUI")]
    Cleanup(BranchCleanupArguments),
}

#[derive(Debug, Subcommand)]
enum WorktreeCommands {
    /// 在交互式 TUI 中审计并删除 linked worktree。
    #[command(about = "Audit and remove linked worktrees in an interactive TUI")]
    Cleanup,
}

#[derive(Debug, Subcommand)]
enum JwtCommands {
    /// 解码 JWT header 与 claims，但不验证签名。
    #[command(about = "Decode a JWT without verifying its signature")]
    Inspect {
        #[arg(
            help = "JWT text, file path (use ./ for token-like names), or - for stdin. Omit to paste without echo or read a pipe. Inline tokens may appear in shell history and process listings."
        )]
        token_or_path: Option<PathBuf>,
    },
}

#[derive(Debug, Subcommand)]
enum SshCommands {
    /// 输出 OpenSSH 私钥中包含的公钥，无需解密。
    #[command(
        about = "Print the public key embedded in an OpenSSH private key (no passphrase needed)"
    )]
    PublicKey {
        /// 私钥文件；省略或使用 - 时从 stdin 读取
        #[arg(help = "OpenSSH private key file, or - to read from standard input")]
        path: Option<PathBuf>,
    },
}

#[derive(Debug, Args)]
struct BranchCleanupArguments {
    /// 删除前更新并 prune 远端 refs
    #[arg(long, help = "Fetch and prune all remotes before checking branches")]
    update: bool,
    #[command(subcommand)]
    subcommand: Option<BranchCleanupCommands>,
}

#[derive(Debug, Subcommand)]
enum BranchCleanupCommands {
    /// 管理当前仓库的持久化 exclude 规则。
    #[command(about = "Manage repository-local branch exclusion rules")]
    Exclude {
        #[command(subcommand)]
        subcommand: ExcludeCommands,
    },
}

#[derive(Debug, Subcommand)]
enum ExcludeCommands {
    /// 添加 branch name 或 glob。
    #[command(about = "Add branch names or globs to the exclusion list")]
    Add {
        /// 要添加的 branch name 或 glob
        #[arg(help = "Branch names or globs to add")]
        patterns: Vec<String>,
        /// 添加当前 branch
        #[arg(long, help = "Add the currently checked-out branch")]
        current: bool,
    },
    /// 移除 branch name 或 glob。
    #[command(about = "Remove branch names or globs from the exclusion list")]
    Remove {
        /// 要移除的 branch name 或 glob
        #[arg(required = true, help = "Branch names or globs to remove")]
        patterns: Vec<String>,
    },
    /// 列出所有规则。
    #[command(about = "List repository-local branch exclusion rules")]
    List,
}

#[derive(Debug, Subcommand)]
enum SkillCommands {
    /// 安装、修复或手动更新内置 skill。
    #[command(about = "Install or repair the bundled dcx skill")]
    Install {
        /// 备份并接管非托管的同名 skill
        #[arg(long, help = "Back up and replace an unmanaged skill directory")]
        force: bool,
    },
    /// 查看安装状态。
    #[command(about = "Show whether the bundled dcx skill is current")]
    Status,
    /// 输出实际安装路径。
    #[command(about = "Print the resolved installation path")]
    Path,
    /// 卸载由 dcx 管理的文件。
    #[command(about = "Remove files managed by dcx from the installed skill")]
    Uninstall,
}

fn main() -> AnyResult {
    clap_complete::CompleteEnv::with_factory(Command::command).complete();

    let parsed = Command::parse();
    if let Some(shell) = parsed.install_completion {
        return completion::install(shell);
    }
    let command = parsed
        .subcommand
        .expect("clap requires either a subcommand or --install-completion");
    if !matches!(command, Commands::Skill { .. } | Commands::Prompt { .. })
        && let Err(error) = skill::auto_update()
    {
        eprintln!("warning: failed to update dcx-cli skill: {error:#}");
    }

    match command {
        Commands::Prompt { subcommand } => prompt::run(subcommand),
        Commands::Qr {
            text,
            stdin: _,
            output,
        } => {
            let text = match text {
                Some(text) => text,
                None => {
                    let mut text = String::new();
                    io::stdin().read_to_string(&mut text)?;
                    text
                }
            };
            qr::generate(
                &text,
                output.as_deref(),
                io::stdout().is_terminal(),
                io::BufWriter::new(io::stdout()),
            )
        }
        Commands::Ssh {
            subcommand: SshCommands::PublicKey { path },
        } => match path.as_deref() {
            Some(path) if path.as_os_str() != "-" => {
                let file = std::fs::File::open(path).map_err(|error| {
                    anyhow::anyhow!("failed to open {}: {error}", path.display())
                })?;
                ssh::public_key(file, io::BufWriter::new(io::stdout()))
            }
            _ => ssh::public_key(io::stdin().lock(), io::BufWriter::new(io::stdout())),
        },
        Commands::Feed { path } => feed::browse(&path),
        Commands::Sort {
            path,
            size_limit,
            uniq,
            trim_whitespace,
        } => sort_file(&path, size_limit.bytes() as u64, uniq, trim_whitespace),
        Commands::Uniq { count } => {
            uniq_any_order(io::stdin().lock(), io::BufWriter::new(io::stdout()), count)?;
            Ok(())
        }
        Commands::Git {
            subcommand:
                GitCommands::Branch {
                    subcommand: BranchCommands::Cleanup(arguments),
                },
        } => match arguments.subcommand {
            Some(BranchCleanupCommands::Exclude { subcommand }) => match subcommand {
                ExcludeCommands::Add { patterns, current } => git::exclude_add(&patterns, current),
                ExcludeCommands::Remove { patterns } => git::exclude_remove(&patterns),
                ExcludeCommands::List => git::exclude_list(),
            },
            None => git::branch_cleanup(arguments.update),
        },
        Commands::Git {
            subcommand:
                GitCommands::Worktree {
                    subcommand: WorktreeCommands::Cleanup,
                },
        } => git::worktree_cleanup(),
        Commands::Jwt {
            subcommand: JwtCommands::Inspect { token_or_path },
        } => match token_or_path.as_deref() {
            None if io::stdin().is_terminal() => {
                let token = jwt::prompt_token()?;
                jwt::inspect(token.as_bytes(), io::BufWriter::new(io::stdout()))
            }
            Some(path) if path.as_os_str() != "-" => {
                let writer = io::BufWriter::new(io::stdout());
                if let Some(token) = path
                    .to_str()
                    .map(str::trim)
                    .filter(|s| jwt::looks_like_token(s))
                {
                    return jwt::inspect(token.as_bytes(), writer);
                }
                let file = std::fs::File::open(path)
                    .map_err(|error| anyhow::anyhow!("failed to open JWT file: {error}"))?;
                jwt::inspect(file, writer)
            }
            _ => jwt::inspect(io::stdin().lock(), io::BufWriter::new(io::stdout())),
        },
        Commands::Skill { subcommand } => match subcommand {
            SkillCommands::Install { force } => skill::install(force),
            SkillCommands::Status => {
                if !skill::status()? {
                    std::process::exit(1);
                }
                Ok(())
            }
            SkillCommands::Path => skill::print_path(),
            SkillCommands::Uninstall => skill::uninstall(),
        },
    }
}
