//! Subprocessos do `clippit-correct` sem travar a interface (mesmo padrão da página Modelos).

use gtk::gio::prelude::*;

pub fn corrector() -> std::path::PathBuf {
    clippit_core::tools::tool("clippit-correct")
}

/// Desliga o modelo local para a próxima tarefa subir com a escolha nova.
///
/// Roda em segundo plano: o `clippit-correct --stop` manda SIGTERM ao llama-server e pode esperar até
/// ~8 s pelo processo; o servidor em modo `--serve` adia ainda mais se houver resposta em andamento.
pub fn restart_ai() {
    let exe = corrector();
    std::thread::spawn(move || {
        let _ = std::process::Command::new(exe).arg("--stop").status();
    });
}

fn subprocess(args: &[&str], stdin: bool) -> Result<gtk::gio::Subprocess, gtk::glib::Error> {
    let exe = corrector();
    let mut argv: Vec<&std::ffi::OsStr> = vec![exe.as_os_str()];
    argv.extend(args.iter().map(|a| std::ffi::OsStr::new(*a)));
    let mut flags = gtk::gio::SubprocessFlags::STDOUT_PIPE;
    if stdin {
        flags |= gtk::gio::SubprocessFlags::STDIN_PIPE;
    }
    gtk::gio::Subprocess::newv(&argv, flags)
}

/// Saída inteira, assíncrona (ex.: `--provedores`).
pub fn run_async(args: &[&str], done: impl Fn(String) + 'static) {
    match subprocess(args, false) {
        Ok(p) => p.communicate_utf8_async(None, gtk::gio::Cancellable::NONE, move |r| {
            done(extrair_stdout(r))
        }),
        Err(_) => done(String::new()),
    }
}

/// Com texto na entrada padrão (chave de API, JSON de provedor personalizado).
pub fn run_async_stdin(args: &[&str], stdin: &str, done: impl Fn(String) + 'static) {
    match subprocess(args, true) {
        Ok(p) => p.communicate_utf8_async(
            Some(stdin.to_string()),
            gtk::gio::Cancellable::NONE,
            move |r| done(extrair_stdout(r)),
        ),
        Err(_) => done(String::new()),
    }
}

fn extrair_stdout(
    r: Result<(Option<gtk::glib::GString>, Option<gtk::glib::GString>), gtk::glib::Error>,
) -> String {
    r.ok()
        .and_then(|(o, _)| o)
        .map(|g| g.to_string())
        .unwrap_or_default()
}

/// Uma linha de stdout por vez (download, OAuth `provedor-entrar`).
pub fn stream(args: &[&str], on_line: impl Fn(&str) + 'static, on_end: impl Fn(bool) + 'static) {
    let proc = match subprocess(args, false) {
        Ok(p) => p,
        Err(_) => return on_end(false),
    };
    let Some(stdout) = proc.stdout_pipe() else {
        return on_end(false);
    };
    let input = gtk::gio::DataInputStream::new(&stdout);
    ler_linhas(
        input,
        std::rc::Rc::new(on_line),
        std::rc::Rc::new(on_end),
        false,
    );
}

fn ler_linhas(
    input: gtk::gio::DataInputStream,
    on_line: std::rc::Rc<dyn Fn(&str)>,
    on_end: std::rc::Rc<dyn Fn(bool)>,
    ok: bool,
) {
    let i2 = input.clone();
    input.read_line_utf8_async(
        gtk::glib::Priority::DEFAULT,
        gtk::gio::Cancellable::NONE,
        move |res| match res {
            Ok(Some(line)) => {
                let ok = ok || line.starts_with("OK ");
                on_line(line.trim_end());
                ler_linhas(i2, on_line, on_end, ok);
            }
            _ => on_end(ok),
        },
    );
}
