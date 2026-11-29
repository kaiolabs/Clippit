use super::{key_row, switch_row};
use crate::ui::conf;
use crate::ui::corretor_conf::{
    adicionar_app, formatar_apps_ignorados, idiomas_corretor_de, idle_seconds_de, indice_idiomas,
    indice_idle, indice_pausa, indice_selo_some, indice_threads, indice_trecho, legenda_prova,
    ler_ultima_prova, nucleos_disp, parse_apps_ignorados, pausa_ms_de, remover_app,
    rotulos_threads, selo_posicao_de, selo_some_de, selo_tamanho_de, threads_de,
    trecho_palavras_de, verificar_modo_conf, verificar_modo_de, verificar_sozinho_para,
    VerificarModo, IDIOMAS_OPCOES, IDLE_OPCOES, PAUSA_OPCOES, SELO_POSICAO_OPCOES,
    SELO_SOME_OPCOES, SELO_TAMANHO_OPCOES, THREADS_AUTO, TRECHO_OPCOES, VERIFICAR_MODOS,
};
use crate::ui::modelos::{self, restart_ai};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::RefCell;
use std::rc::Rc;

fn corrector_cmd() -> std::path::PathBuf {
    clippit_core::tools::tool("clippit-correct")
}

fn combo_predefinido(
    title: &str,
    subtitle: &str,
    rotulos: &[&str],
    inicial: u32,
    chave: &'static str,
    valor_de_indice: impl Fn(usize) -> String + 'static,
) -> adw::ComboRow {
    let row = adw::ComboRow::new();
    row.set_title(title);
    row.set_subtitle(subtitle);
    row.set_model(Some(&gtk::StringList::new(rotulos)));
    let idx = inicial as usize;
    row.set_selected(idx.min(rotulos.len().saturating_sub(1)) as u32);
    row.connect_selected_notify(move |r| {
        conf::set(chave, &valor_de_indice(r.selected() as usize));
    });
    row
}

fn model_status() -> (bool, String) {
    let out = std::process::Command::new(corrector_cmd())
        .arg("--status")
        .output();
    match out {
        Ok(o) => {
            let s = String::from_utf8_lossy(&o.stdout).trim().to_string();
            let on = s.starts_with("ligado");
            let detail = s
                .split("rodando em ")
                .nth(1)
                .map(|d| {
                    d.trim_end_matches(')')
                        .replace("Vulkan1", "placa de vídeo NVIDIA")
                        .replace("cpu", "processador")
                })
                .unwrap_or_default();
            (on, detail)
        }
        Err(_) => (
            false,
            "clippit-correct não encontrado (~/.local/bin ou PATH)".into(),
        ),
    }
}

fn gravar_verificar_modo(m: VerificarModo) {
    let _ = conf::set_many(&[
        ("verificar_modo", verificar_modo_conf(m)),
        (
            "verificar_sozinho",
            if verificar_sozinho_para(m) {
                "true"
            } else {
                "false"
            },
        ),
    ]);
}

fn fill_apps(lista_grupo: &adw::PreferencesGroup, linhas: &Rc<RefCell<Vec<adw::ActionRow>>>) {
    for r in linhas.borrow_mut().drain(..) {
        lista_grupo.remove(&r);
    }
    let apps = parse_apps_ignorados(&conf::get("apps_ignorados").unwrap_or_default());
    if apps.is_empty() {
        let row = adw::ActionRow::new();
        row.set_title("Nenhum app na lista");
        row.set_subtitle("O corretor aparece em todos os apps");
        lista_grupo.add(&row);
        linhas.borrow_mut().push(row);
        return;
    }
    for id in apps {
        let row = adw::ActionRow::new();
        row.set_title(&id);
        let rm = gtk::Button::from_icon_name("user-trash-symbolic");
        rm.add_css_class("clip-icon");
        rm.set_valign(gtk::Align::Center);
        rm.set_tooltip_text(Some("Remover"));
        let grupo_rm = lista_grupo.clone();
        let linhas_rm = linhas.clone();
        let id_rm = id.clone();
        rm.connect_clicked(move |_| {
            let atual = parse_apps_ignorados(&conf::get("apps_ignorados").unwrap_or_default());
            let nova = remover_app(&atual, &id_rm);
            conf::set("apps_ignorados", &formatar_apps_ignorados(&nova));
            fill_apps(&grupo_rm, &linhas_rm);
        });
        row.add_suffix(&rm);
        row.set_activatable_widget(Some(&rm));
        lista_grupo.add(&row);
        linhas.borrow_mut().push(row);
    }
}

pub fn create_page() -> gtk::Widget {
    let page = adw::PreferencesPage::new();
    page.set_hexpand(true);
    page.set_vexpand(true);

    // ---- Corretor de texto
    let ativo_grupo = adw::PreferencesGroup::new();
    ativo_grupo.set_title("Corretor de texto");
    ativo_grupo.set_description(Some(
        "Verifica o que você digita em qualquer app e mostra as sugestões num selo ao lado do campo.",
    ));
    ativo_grupo.add(&switch_row(
        "Corretor ativo",
        "Mostra o selo de sugestões nos campos de texto",
        "tools-check-spelling-symbolic",
        "ativo",
        true,
    ));

    let modo_atual = verificar_modo_de(
        conf::get("verificar_modo").as_deref(),
        conf::get("verificar_sozinho").as_deref(),
    );
    let modo = adw::ComboRow::new();
    modo.set_title("Quando verificar");
    modo.set_subtitle("Define se o corretor age sozinho ou só quando você pede");
    modo.set_model(Some(&gtk::StringList::new(
        &VERIFICAR_MODOS
            .iter()
            .map(|(_, t, _)| *t)
            .collect::<Vec<_>>(),
    )));
    modo.set_selected(
        VERIFICAR_MODOS
            .iter()
            .position(|(m, _, _)| *m == modo_atual)
            .unwrap_or(0) as u32,
    );
    modo.connect_selected_notify(move |row| {
        let m = VERIFICAR_MODOS
            .get(row.selected() as usize)
            .map(|(m, _, _)| *m)
            .unwrap_or(VerificarModo::Digitando);
        gravar_verificar_modo(m);
    });
    ativo_grupo.add(&modo);
    page.add(&ativo_grupo);

    // ---- Tempos
    let tempos = adw::PreferencesGroup::new();
    tempos.set_title("Tempos");
    tempos.set_description(Some(
        "Pausa antes de checar e quanto texto entra em cada verificação.",
    ));
    let pausa_v = pausa_ms_de(conf::get("pausa_ms").as_deref());
    tempos.add(&combo_predefinido(
        "Pausa antes de verificar",
        "No modo «Enquanto digito»: espera sem teclas antes de checar",
        &PAUSA_OPCOES.iter().map(|(_, l)| *l).collect::<Vec<_>>(),
        indice_pausa(pausa_v) as u32,
        "pausa_ms",
        |i| {
            PAUSA_OPCOES
                .get(i)
                .map(|(n, _)| n.to_string())
                .unwrap_or_else(|| "500".into())
        },
    ));
    let trecho_v = trecho_palavras_de(conf::get("trecho_palavras").as_deref());
    tempos.add(&combo_predefinido(
        "Tamanho do trecho",
        "Menos palavras = mais rápido; mais palavras = mais contexto",
        &TRECHO_OPCOES.iter().map(|(_, l)| *l).collect::<Vec<_>>(),
        indice_trecho(trecho_v) as u32,
        "trecho_palavras",
        |i| {
            TRECHO_OPCOES
                .get(i)
                .map(|(n, _)| n.to_string())
                .unwrap_or_else(|| "16".into())
        },
    ));
    page.add(&tempos);

    // ---- O que corrigir
    let corrigir = adw::PreferencesGroup::new();
    corrigir.set_title("O que corrigir");
    corrigir.set_description(Some(
        "Tipos de ajuste que o corretor pode sugerir (dicionário e IA).",
    ));
    for (key, title, sub) in [
        (
            "corrigir_ortografia",
            "Ortografia",
            "Palavras escritas de forma errada",
        ),
        ("corrigir_acentos", "Acentos", "Sugere acentuação correta"),
        (
            "corrigir_pontuacao",
            "Pontuação",
            "Vírgulas, pontos e outros sinais",
        ),
        (
            "corrigir_maiusculas",
            "Maiúsculas",
            "Início de frase e nomes próprios",
        ),
        (
            "corrigir_girias",
            "Gírias e abreviações",
            "Ex.: «vc» → «você», «blz» → «beleza»",
        ),
    ] {
        corrigir.add(&switch_row(title, sub, "", key, true));
    }
    page.add(&corrigir);

    // ---- Onde vale
    let onde = adw::PreferencesGroup::new();
    onde.set_title("Onde vale");
    onde.set_description(Some(
        "Idiomas considerados corretos e apps em que o selo fica oculto.",
    ));
    let idioma_v = idiomas_corretor_de(conf::get("idiomas_corretor").as_deref());
    let idiomas = adw::ComboRow::new();
    idiomas.set_title("Idiomas aceitos");
    idiomas
        .set_subtitle("Palavras em inglês não são marcadas como erro se ambos estiverem ligados");
    idiomas.set_model(Some(&gtk::StringList::new(
        &IDIOMAS_OPCOES.iter().map(|(_, l)| *l).collect::<Vec<_>>(),
    )));
    idiomas.set_selected(indice_idiomas(idioma_v) as u32);
    idiomas.connect_selected_notify(move |row| {
        let v = IDIOMAS_OPCOES
            .get(row.selected() as usize)
            .map(|(k, _)| *k)
            .unwrap_or("pt,en");
        conf::set("idiomas_corretor", v);
    });
    onde.add(&idiomas);

    let apps_cabeca = adw::ActionRow::new();
    apps_cabeca.set_title("Apps ignorados");
    apps_cabeca.set_subtitle(
        "Identificador do app (nome do .desktop sem a extensão, ou a classe da janela). Ex.: org.gnome.Terminal",
    );
    onde.add(&apps_cabeca);

    let lista_apps = adw::PreferencesGroup::new();
    let linhas_apps: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();
    fill_apps(&lista_apps, &linhas_apps);
    onde.add(&lista_apps);

    let add_app = adw::EntryRow::new();
    add_app.set_title("Adicionar app");
    add_app.set_show_apply_button(true);
    {
        let lista_apps = lista_apps.clone();
        let linhas_apps = linhas_apps.clone();
        add_app.connect_apply(move |row| {
            let texto = row.text().to_string();
            row.set_text("");
            let atual = parse_apps_ignorados(&conf::get("apps_ignorados").unwrap_or_default());
            let nova = adicionar_app(&atual, &texto);
            conf::set("apps_ignorados", &formatar_apps_ignorados(&nova));
            fill_apps(&lista_apps, &linhas_apps);
        });
    }
    onde.add(&add_app);
    page.add(&onde);

    // ---- Selo
    let selo = adw::PreferencesGroup::new();
    selo.set_title("Selo");
    selo.set_description(Some("Aparência e comportamento do selo ao lado do texto."));
    let tam = selo_tamanho_de(conf::get("selo_tamanho").as_deref());
    let tam_row = adw::ComboRow::new();
    tam_row.set_title("Tamanho");
    tam_row.set_subtitle("Quanto o selo ocupa na tela");
    tam_row.set_model(Some(&gtk::StringList::new(
        &SELO_TAMANHO_OPCOES
            .iter()
            .map(|(_, l)| *l)
            .collect::<Vec<_>>(),
    )));
    tam_row.set_selected(
        SELO_TAMANHO_OPCOES
            .iter()
            .position(|(k, _)| *k == tam)
            .unwrap_or(1) as u32,
    );
    tam_row.connect_selected_notify(move |row| {
        let v = SELO_TAMANHO_OPCOES
            .get(row.selected() as usize)
            .map(|(k, _)| *k)
            .unwrap_or("normal");
        conf::set("selo_tamanho", v);
    });
    selo.add(&tam_row);

    let pos = selo_posicao_de(conf::get("selo_posicao").as_deref());
    let pos_row = adw::ComboRow::new();
    pos_row.set_title("Posição");
    pos_row.set_subtitle("Onde o selo aparece em relação ao cursor");
    pos_row.set_model(Some(&gtk::StringList::new(
        &SELO_POSICAO_OPCOES
            .iter()
            .map(|(_, l)| *l)
            .collect::<Vec<_>>(),
    )));
    pos_row.set_selected(
        SELO_POSICAO_OPCOES
            .iter()
            .position(|(k, _)| *k == pos)
            .unwrap_or(0) as u32,
    );
    pos_row.connect_selected_notify(move |row| {
        let v = SELO_POSICAO_OPCOES
            .get(row.selected() as usize)
            .map(|(k, _)| *k)
            .unwrap_or("abaixo");
        conf::set("selo_posicao", v);
    });
    selo.add(&pos_row);

    let some_v = selo_some_de(conf::get("selo_some_ok").as_deref());
    selo.add(&combo_predefinido(
        "Esconder «Sem erros»",
        "Some o selo depois de mostrar que não há correções",
        &SELO_SOME_OPCOES.iter().map(|(_, l)| *l).collect::<Vec<_>>(),
        indice_selo_some(some_v) as u32,
        "selo_some_ok",
        |i| {
            SELO_SOME_OPCOES
                .get(i)
                .map(|(n, _)| n.to_string())
                .unwrap_or_else(|| "0".into())
        },
    ));
    page.add(&selo);

    // ---- Modelo local
    let model = adw::PreferencesGroup::new();
    model.set_title("Modelo local");
    model.set_description(Some(
        "O modelo sobe quando precisa e desliga sozinho depois de ficar parado. Modelo e arquivos: página Modelos de IA.",
    ));

    let game = adw::ActionRow::new();
    game.set_title("Modo jogo");
    game.set_subtitle(&format!(
        "Tira o modelo da placa de vídeo para jogos e renders; o corretor continua no processador. Atalho: {}",
        crate::ui::atalhos::pretty(&crate::ui::atalhos::current("modo_jogo"))
    ));
    let game_sw = gtk::Switch::new();
    game_sw.set_valign(gtk::Align::Center);
    let flag = std::path::PathBuf::from(
        std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into()),
    )
    .join("clippit-correct/modo-jogo");
    game_sw.set_active(flag.exists());
    {
        let flag = flag.clone();
        game_sw.connect_state_set(move |_, on| {
            if on != flag.exists() {
                let _ = std::process::Command::new(corrector_cmd())
                    .args(["--modo-jogo", if on { "on" } else { "off" }])
                    .spawn();
            }
            gtk::glib::Propagation::Proceed
        });
    }
    {
        let game_sw = game_sw.clone();
        gtk::glib::timeout_add_seconds_local(2, move || {
            if game_sw.root().is_none() {
                return gtk::glib::ControlFlow::Break;
            }
            let on = flag.exists();
            if game_sw.is_active() != on {
                game_sw.set_state(on);
                game_sw.set_active(on);
            }
            gtk::glib::ControlFlow::Continue
        });
    }
    game.add_suffix(&game_sw);
    game.set_activatable_widget(Some(&game_sw));
    model.add(&game);

    let status = adw::ActionRow::new();
    status.set_title("Situação agora");
    let pill = gtk::Label::new(None);
    pill.add_css_class("clip-pill");
    pill.set_valign(gtk::Align::Center);
    let stop = gtk::Button::with_label("Desligar agora");
    stop.add_css_class("clip-btn");
    stop.set_valign(gtk::Align::Center);
    status.add_suffix(&pill);
    status.add_suffix(&stop);

    let refresh = {
        let pill = pill.clone();
        let status = status.clone();
        let stop = stop.clone();
        move || {
            let (on, detail) = model_status();
            pill.set_text(if on { "Ligado" } else { "Desligado" });
            pill.remove_css_class(if on { "off" } else { "on" });
            pill.add_css_class(if on { "on" } else { "off" });
            status.set_subtitle(if on {
                detail.as_str()
            } else {
                "Sobe sozinho na próxima correção"
            });
            stop.set_sensitive(on);
        }
    };
    refresh();
    {
        let refresh = refresh.clone();
        stop.connect_clicked(move |_| {
            let _ = std::process::Command::new(corrector_cmd())
                .arg("--stop")
                .status();
            refresh();
        });
    }
    {
        let pill = pill.clone();
        gtk::glib::timeout_add_seconds_local(3, move || {
            if pill.root().is_none() {
                return gtk::glib::ControlFlow::Break;
            }
            refresh();
            gtk::glib::ControlFlow::Continue
        });
    }
    model.add(&status);

    let idle_v = idle_seconds_de(conf::get("idle_seconds").as_deref());
    model.add(&combo_predefinido(
        "Desligar o modelo parado",
        "Tempo sem uso antes de liberar memória da placa ou do processador",
        &IDLE_OPCOES.iter().map(|(_, l)| *l).collect::<Vec<_>>(),
        indice_idle(idle_v) as u32,
        "idle_seconds",
        |i| {
            IDLE_OPCOES
                .get(i)
                .map(|(n, _)| n.to_string())
                .unwrap_or_else(|| "60".into())
        },
    ));

    let nucleos = nucleos_disp();
    let threads_opts = rotulos_threads(nucleos);
    let threads_atual = threads_de(conf::get("threads").as_deref());
    let threads_row = adw::ComboRow::new();
    threads_row.set_title("Threads do modelo");
    threads_row.set_subtitle("Automático usa metade dos núcleos (entre 2 e 8)");
    threads_row.set_model(Some(&gtk::StringList::new(
        &threads_opts
            .iter()
            .map(|(_, l)| l.as_str())
            .collect::<Vec<_>>(),
    )));
    threads_row.set_selected(indice_threads(threads_atual, nucleos) as u32);
    threads_row.connect_selected_notify(move |row| {
        let v = threads_opts
            .get(row.selected() as usize)
            .map(|(n, _)| *n)
            .unwrap_or(THREADS_AUTO);
        if v == THREADS_AUTO {
            conf::set("threads", "");
        } else {
            conf::set("threads", &v.to_string());
        }
    });
    model.add(&threads_row);

    let info = modelos::info();
    let device = adw::ComboRow::new();
    device.set_title("Placa ou processador");
    device.set_subtitle("Igual à página Modelos de IA; reinicia o motor ao trocar");
    let mut dev_opts: Vec<(&'static str, &'static str)> = vec![("auto", "Automático")];
    for g in modelos::gpus(&info) {
        match g.as_str() {
            "nvidia" => dev_opts.push(("nvidia", "Placa de vídeo NVIDIA")),
            "amd" => dev_opts.push(("amd", "Placa de vídeo AMD")),
            "intel" => dev_opts.push(("intel", "Placa integrada Intel")),
            _ => {}
        }
    }
    dev_opts.push(("cpu", "Só processador"));
    device.set_model(Some(&gtk::StringList::new(
        &dev_opts.iter().map(|(_, l)| *l).collect::<Vec<_>>(),
    )));
    let dev_atual = conf::get("device").unwrap_or_else(|| "auto".into());
    device.set_selected(
        dev_opts
            .iter()
            .position(|(k, _)| *k == dev_atual)
            .unwrap_or(0) as u32,
    );
    device.connect_selected_notify(move |row| {
        conf::set("device", dev_opts[row.selected() as usize].0);
        restart_ai();
    });
    model.add(&device);
    page.add(&model);

    // ---- Qualidade
    let quality = adw::PreferencesGroup::new();
    quality.set_title("Qualidade");
    quality.set_description(Some(
        "Uma prova com frases de exemplo e as correções que você aplicou. A nota mostra se as mudanças melhoram o corretor.",
    ));
    let score = adw::ActionRow::new();
    score.set_title("Nota da última prova");
    let run = gtk::Button::with_label("Rodar a prova");
    run.add_css_class("clip-btn");
    run.set_valign(gtk::Align::Center);
    score.add_suffix(&run);
    let show_last = {
        let score = score.clone();
        move || {
            let hist = dirs::data_dir()
                .unwrap_or_default()
                .join("clippit/aprendizado/prova-historico.jsonl");
            let subtitle = std::fs::read_to_string(&hist)
                .ok()
                .as_deref()
                .and_then(ler_ultima_prova)
                .map(|r| legenda_prova(&r))
                .unwrap_or_else(|| "Ainda não rodou".to_string());
            score.set_subtitle(&subtitle);
        }
    };
    show_last();
    {
        let show_last = show_last.clone();
        let score = score.clone();
        run.connect_clicked(move |btn| {
            btn.set_sensitive(false);
            score.set_subtitle("Rodando… (uns 30 a 60 segundos)");
            let (tx, rx) = std::sync::mpsc::channel::<()>();
            std::thread::spawn(move || {
                let _ = std::process::Command::new(corrector_cmd())
                    .arg("--prova")
                    .output();
                let _ = tx.send(());
            });
            let btn = btn.clone();
            let show_last = show_last.clone();
            gtk::glib::timeout_add_local(std::time::Duration::from_millis(500), move || {
                if rx.try_recv().is_ok() {
                    btn.set_sensitive(true);
                    show_last();
                    return gtk::glib::ControlFlow::Break;
                }
                gtk::glib::ControlFlow::Continue
            });
        });
    }
    quality.add(&score);
    page.add(&quality);

    // ---- Atalhos
    let keys = adw::PreferencesGroup::new();
    keys.set_title("Atalhos");
    keys.set_description(Some(
        "Só valem enquanto o selo ou o painel de sugestões está na tela.",
    ));
    let open = crate::ui::atalhos::pretty(&crate::ui::atalhos::current("sugestoes"));
    let all = crate::ui::atalhos::pretty(&crate::ui::atalhos::current("aplicar"));
    keys.add(&key_row(
        &[open.as_str()],
        "Abrir ou fechar as sugestões",
        "O mesmo que clicar no selo",
    ));
    keys.add(&key_row(
        &[all.as_str(), "Ctrl+S"],
        "Corrigir tudo",
        "Ctrl+S não vale em editores, onde é salvar",
    ));
    keys.add(&key_row(&["Esc"], "Fechar o painel", ""));
    keys.add(&key_row(
        &["Ctrl+Z"],
        "Desfazer uma correção",
        "No próprio app",
    ));
    let game_key = crate::ui::atalhos::pretty(&crate::ui::atalhos::current("modo_jogo"));
    keys.add(&key_row(
        &[game_key.as_str()],
        "Modo jogo",
        "Libera a placa de vídeo; aperte de novo para voltar (vale em qualquer lugar)",
    ));
    page.add(&keys);

    page.upcast()
}
