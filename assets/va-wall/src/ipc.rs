use std::env;
use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::process::Command;
use std::time::Duration;

pub fn socket_path() -> PathBuf {
    if let Ok(xdg) = env::var("XDG_RUNTIME_DIR")
        && !xdg.is_empty()
    {
        return PathBuf::from(xdg).join("va-wall.sock");
    }
    let uid = unsafe { libc_getuid() };
    PathBuf::from(format!("/tmp/va-wall-{uid}.sock"))
}

unsafe extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}

pub struct IpcServer {
    listener: UnixListener,
    path: PathBuf,
}

impl IpcServer {
    pub fn bind() -> Result<Self, String> {
        let path = socket_path();
        if path.exists() {
            // Only remove stale socket if nothing is listening
            if UnixStream::connect(&path).is_ok() {
                return Err(format!("va-wall daemon already running at {}", path.display()));
            }
            let _ = std::fs::remove_file(&path);
        }
        let listener =
            UnixListener::bind(&path).map_err(|e| format!("bind {}: {e}", path.display()))?;
        listener
            .set_nonblocking(true)
            .map_err(|e| format!("set_nonblocking: {e}"))?;
        Ok(Self { listener, path })
    }

    pub fn poll_commands<F: FnMut(&str) -> String>(&self, mut handler: F) {
        for _ in 0..8 {
            match self.listener.accept() {
                Ok((mut stream, _)) => {
                    let _ = stream.set_read_timeout(Some(Duration::from_millis(100)));
                    let _ = stream.set_write_timeout(Some(Duration::from_millis(100)));
                    let mut line = String::new();
                    let mut reader = BufReader::new(&stream);
                    if reader.read_line(&mut line).is_ok() {
                        let cmd = line.trim();
                        let reply = handler(cmd);
                        let _ = stream.write_all(reply.as_bytes());
                        if !reply.ends_with('\n') {
                            let _ = stream.write_all(b"\n");
                        }
                    }
                }
                Err(ref e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
    }
}

impl Drop for IpcServer {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path);
    }
}

pub fn socket_exists() -> bool {
    socket_path().exists()
}

pub fn send_command(cmd: &str) -> Result<String, String> {
    let path = socket_path();
    let mut stream = UnixStream::connect(&path).map_err(|_| {
        format!(
            "va-wall daemon is not running ({}). Start it with `systemctl --user start va-wall` or `va-wall`.",
            path.display()
        )
    })?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    stream
        .write_all(format!("{cmd}\n").as_bytes())
        .map_err(|e| format!("write error: {e}"))?;
    let _ = stream.shutdown(std::net::Shutdown::Write);
    let mut resp = String::new();
    stream
        .read_to_string(&mut resp)
        .map_err(|e| format!("read error: {e}"))?;
    Ok(resp)
}

fn print_cli_help() {
    println!(
        "\
Commands (single-letter shortcuts or full names):
  n, next                 Next wallpaper in playlist
  p, prev                 Previous wallpaper in playlist
  g, jump <#|name>        Jump to video by 1-based number or filename match
  ls, list                Show playlist (active '>', favorite '★')
  find <text>             Search playlist by filename
  t, toggle               Pause / resume video manually
  pause / resume          Explicit video pause or resume
  playlist-pause/resume   Freeze or resume slideshow rotation (keeps video playing)
  playlist-toggle         Toggle slideshow rotation pause
  s, shuffle [on|off]     Toggle/set non-repeating shuffle
  l, loop [all|one]       Switch between loop all and loop one
  *, fav                  Toggle favorite on current wallpaper
  fo, fav-only [on|off]   Play only favorited wallpapers
  ss, slideshow <secs>    Auto-rotate interval (0 or 'off' disables)
  dir [<path>]            Show or change wallpaper folder (~ allowed)
  exclude <#|cur>         Exclude video from playlist (non-destructive)
  excluded                List excluded videos
  include <#|name>        Restore an excluded video to playlist
  info [<#|cur|excl:#>]   Probe native video specs
  fit <cover|fit|stretch> Switch aspect scaling mode live
  scale <default|hq|fast> Scaling mode ('default' = VeBox/SFC, 0% 3D)
  speed <0.25..4.0>       Playback speed multiplier
  fps <auto|0|24|30|60>   Override FPS or return to dynamic 'auto'
  cfps <fps>              Set global FPS used behind translucent apps
  video-cfps <#|cur> <v>  Per-video translucent FPS override (or 'default')
  color <b|c|s|h> <val>   VeBox color balance (b/h: -1..1, c/s: 0..2)
  color reset             Reset color balance to neutral
  set <key> <value>       Set any config key live (transition, dynamic_theme, etc.)
  w, windows              Show active workspace windows & classification
  allow <class>           Mark app class translucent & save
  block <class>           Mark app class opaque (0 fps) & save
  block-title <substr>    Pause whenever window title contains text & save
  rm-rule <name>          Remove a class/title from rules.conf
  r, reload               Reload config.conf, rules.conf, and playlist dir
  st, status              Refresh status header
  state-kv                Machine-readable key=value state dump
  h, help                 Show this help
  q                       Close this CLI (keeps wallpaper running)
  Q                       Stop the va-wall daemon completely"
    );
}

pub fn run_ctl(args: &[String]) -> i32 {
    if args.is_empty() {
        eprintln!("usage: va-wall ctl <command> [args...]  (try `va-wall cli` for interactive mode)");
        return 2;
    }
    let cmd = args.join(" ");
    match send_command(&cmd) {
        Ok(resp) => {
            print!("{resp}");
            0
        }
        Err(e) => {
            eprintln!("va-wall: {e}");
            1
        }
    }
}

pub fn run_interactive_cli(simple: bool) -> i32 {
    if !simple && crate::tui::is_tty() {
        return crate::tui::run_tui();
    }
    run_line_cli()
}

pub fn run_line_cli() -> i32 {
    println!("\x1b[1;36m━━━ va-wall ━━━\x1b[0m  (Zero-copy Intel VA-API + VeBox Live Wallpaper Manager)");

    if send_command("status").is_err() {
        println!("Daemon is not running. Start va-wall.service now? [Y/n] ");
        let _ = std::io::stdout().flush();
        let mut ans = String::new();
        if std::io::stdin().read_line(&mut ans).is_ok() {
            let a = ans.trim().to_ascii_lowercase();
            if a.is_empty() || a == "y" || a == "yes" {
                let _ = Command::new("systemctl")
                    .args(["--user", "start", "va-wall.service"])
                    .status();
                std::thread::sleep(Duration::from_millis(800));
            }
        }
    }

    match send_command("status") {
        Ok(s) => print!("{s}"),
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    }
    println!("Type 'h' for commands, 'q' to close CLI (wallpaper keeps playing).\n");

    let stdin = std::io::stdin();
    loop {
        print!("\x1b[1;34mva-wall>\x1b[0m ");
        if std::io::stdout().flush().is_err() {
            break;
        }
        let mut line = String::new();
        match stdin.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => break,
        }
        let cmd = line.trim();
        if cmd.is_empty() {
            if let Ok(s) = send_command("status") {
                print!("{s}");
            }
            continue;
        }
        match cmd {
            "q" | "exit" => break,
            "h" | "help" | "?" => {
                print_cli_help();
                continue;
            }
            "Q" => {
                match send_command("quit") {
                    Ok(r) => print!("{r}"),
                    Err(e) => eprintln!("{e}"),
                }
                break;
            }
            "st" => match send_command("status") {
                Ok(r) => print!("{r}"),
                Err(e) => eprintln!("{e}"),
            },
            _ => match send_command(cmd) {
                Ok(r) => print!("{r}"),
                Err(e) => eprintln!("{e}"),
            },
        }
    }
    0
}
