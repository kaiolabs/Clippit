use super::apps;
use super::{key_row, switch_row};
use crate::ui::backend::run_async;
use crate::ui::conf;
use crate::ui::corretor_conf::{
    idle_seconds_de, legenda_prova, ler_ultima_prova, montar_combo_idiomas, montar_combo_str,
    montar_combo_threads, montar_combo_u32, nucleos_disp, pausa_ms_de, rotulo_chave_personalizado,
    rotulo_idle_segundos, rotulo_palavras, rotulo_pausa_ms, rotulo_selo_some_seg,
    selo_posicao_bruto, selo_some_de, selo_tamanho_bruto, threads_de, trecho_palavras_de,
    verificar_modo_conf, verificar_modo_de, verificar_sozinho_para, ListaCombo, VerificarModo,
    IDLE_OPCOES, PAUSA_OPCOES, SELO_POSICAO_OPCOES, SELO_SOME_OPCOES, SELO_TAMANHO_OPCOES,
    TRECHO_OPCOES, VERIFICAR_MODOS,
};
use crate::ui::modelos::{self, restart_ai};
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn corrector_cmd() -> std::path::PathBuf {
    clippit_core::tools::tool("clippit-correct")
}

fn ligar_combo(
    filling: &Rc<Cell<bool>>,
    row: &adw::ComboRow,
    lista: ListaCombo,
    gravar: Rc<dyn Fn(&str)>,
) {
    let refs: Vec<&str> = lista.rotulos.iter().map(String::as_str).collect();
    row.set_model(Some(&gtk::StringList::new(&refs)));
    let valores = Rc::new(lista.valores_conf);
    let indice = lista.indice as u32;
    let filling = filling.clone();
    filling.set(true);
    row.set_selected(indice);
    filling.set(false);
    row.connect_selected_notify(move |r| {
        if filling.get() {
            return;
        }
        if let Some(v) = valores.get(r.selected() as usize) {
            gravar(v);
        }
    });
}

fn combo_conf(
    filling: &Rc<Cell<bool>>,
    title: &str,
    subtitle: &str,
    lista: ListaCombo,
    chave: &'static str,
) -> adw::ComboRow {
    let row = adw::ComboRow::new();
    row.set_title(title);
    row.set_subtitle(subtitle);
    let gravar = Rc::new(move |v: &str| {
        conf::set(chave, v);
    });
    ligar_combo(filling, &row, lista, gravar);
    row
}

fn interpretar_status(stdout: &str) -> (bool, String) {
    let s = stdout.trim();
    if s.is_empty() {
        return (
            false,
            "clippit-correct não encontrado (~/.local/bin ou PATH)".into(),
        );
    }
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

fn aplicar_status_ui(
    pill: &gtk::Label,
    status: &adw::ActionRow,
    stop: &gtk::Button,
    on: bool,
    detail: &str,
) {
    pill.set_text(if on { "Ligado" } else { "Desligado" });
    pill.remove_css_class(if on { "off" } else { "on" });
    pill.add_css_class(if on { "on" } else { "off" });
    status.set_subtitle(if on {
        detail
    } else {
        "Sobe sozinho na próxima correção"
    });
    stop.set_sensitive(on);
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

pub fn create_page() -> gtk::Widget {
    let montando = Rc::new(Cell::new(false));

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
    {
        let montando = montando.clone();
        montando.set(true);
        modo.set_selected(
            VERIFICAR_MODOS
                .iter()
                .position(|(m, _, _)| *m == modo_atual)
                .unwrap_or(0) as u32,
        );
        montando.set(false);
        modo.connect_selected_notify(move |row| {
            if montando.get() {
                return;
            }
            let m = VERIFICAR_MODOS
                .get(row.selected() as usize)
                .map(|(m, _, _)| *m)
                .unwrap_or(VerificarModo::Digitando);
            gravar_verificar_modo(m);
        });
    }
    ativo_grupo.add(&modo);
    page.add(&ativo_grupo);

    // ---- Tempos
    let tempos = adw::PreferencesGroup::new();
    tempos.set_title("Tempos");
    tempos.set_description(Some(
        "Pausa antes de checar e quanto texto entra em cada verificação.",
    ));
    let pausa_v = pausa_ms_de(conf::get("pausa_ms").as_deref());
    tempos.add(&combo_conf(
        &montando,
        "Pausa antes de verificar",
        "No modo «Enquanto digito»: espera sem teclas antes de checar",
        montar_combo_u32(pausa_v, &PAUSA_OPCOES, rotulo_pausa_ms),
        "pausa_ms",
    ));
    let trecho_v = trecho_palavras_de(conf::get("trecho_palavras").as_deref());
    tempos.add(&combo_conf(
        &montando,
        "Tamanho do trecho",
        "Menos palavras = mais rápido; mais palavras = mais contexto",
        montar_combo_u32(trecho_v, &TRECHO_OPCOES, rotulo_palavras),
        "trecho_palavras",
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
    onde.set_description(Some("Quais idiomas o corretor considera certos."));
    let idioma_v = conf::get("idiomas_corretor").unwrap_or_else(|| "pt,en".into());
    onde.add(&combo_conf(
        &montando,
        "Idiomas aceitos",
        "Palavras em inglês não são marcadas como erro se ambos estiverem ligados",
        montar_combo_idiomas(&idioma_v),
        "idiomas_corretor",
    ));

    page.add(&onde);

    // ---- Apps ignorados
    let lista_apps = adw::PreferencesGroup::new();
    lista_apps.set_title("Apps ignorados");
    lista_apps.set_description(Some("Nos apps desta lista o selo do corretor não aparece."));
    let linhas_apps: Rc<RefCell<Vec<adw::ActionRow>>> = Rc::default();

    let refazer_apps: Rc<dyn Fn()> = {
        let (lista_apps, linhas_apps) = (lista_apps.clone(), linhas_apps.clone());
        Rc::new(move || apps::preencher(&lista_apps, &linhas_apps))
    };

    let escolher = adw::ActionRow::new();
    escolher.set_title("Escolher entre os apps instalados");
    escolher.set_subtitle("Abre a lista de apps do computador, com busca");
    escolher.add_prefix(&gtk::Image::from_icon_name("view-list-symbolic"));
    escolher.add_suffix(&gtk::Image::from_icon_name("go-next-symbolic"));
    escolher.set_activatable(true);
    escolher.connect_activated({
        let refazer_apps = refazer_apps.clone();
        move |row| apps::escolher_app(row, refazer_apps.clone())
    });
    lista_apps.add(&escolher);

    // Para um app que não está na lista (por exemplo, a classe da janela): digite o id e aperte Enter.
    let digitar = adw::EntryRow::new();
    digitar.set_title("Digitar o id de um app");
    let botao_add = gtk::Button::from_icon_name("list-add-symbolic");
    botao_add.add_css_class("flat");
    botao_add.set_valign(gtk::Align::Center);
    botao_add.set_tooltip_text(Some("Adicionar"));
    digitar.add_suffix(&botao_add);
    let adicionar_do_campo = {
        let (digitar, refazer_apps) = (digitar.clone(), refazer_apps.clone());
        Rc::new(move || {
            let texto = digitar.text().to_string();
            if texto.trim().is_empty() {
                return;
            }
            digitar.set_text("");
            apps::adicionar_digitado(&texto);
            refazer_apps();
        })
    };
    digitar.connect_entry_activated({
        let f = adicionar_do_campo.clone();
        move |_| f()
    });
    botao_add.connect_clicked(move |_| adicionar_do_campo());
    lista_apps.add(&digitar);
    // A lista entra por último: as linhas ficam abaixo dos dois campos acima.
    apps::preencher(&lista_apps, &linhas_apps);
    page.add(&lista_apps);

    // ---- Selo
    let selo = adw::PreferencesGroup::new();
    selo.set_title("Selo");
    selo.set_description(Some(
        "Aparência e comportamento do selo ao lado do texto. Posição e tamanho grande valem só no GNOME.",
    ));
    let tam = selo_tamanho_bruto(conf::get("selo_tamanho").as_deref());
    selo.add(&combo_conf(
        &montando,
        "Tamanho",
        "Quanto o selo ocupa na tela",
        montar_combo_str(&tam, &SELO_TAMANHO_OPCOES, rotulo_chave_personalizado),
        "selo_tamanho",
    ));

    let pos = selo_posicao_bruto(conf::get("selo_posicao").as_deref());
    selo.add(&combo_conf(
        &montando,
        "Posição",
        "Onde o selo aparece em relação ao cursor",
        montar_combo_str(&pos, &SELO_POSICAO_OPCOES, rotulo_chave_personalizado),
        "selo_posicao",
    ));

    let some_v = selo_some_de(conf::get("selo_some_ok").as_deref());
    selo.add(&combo_conf(
        &montando,
        "Esconder «Sem erros»",
        "Some o selo depois de mostrar que não há correções",
        montar_combo_u32(some_v, &SELO_SOME_OPCOES, rotulo_selo_some_seg),
        "selo_some_ok",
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

    let status_em_andamento = Rc::new(Cell::new(false));
    let refresh: Rc<dyn Fn()> = {
        let pill = pill.clone();
        let status = status.clone();
        let stop = stop.clone();
        let em_andamento = status_em_andamento.clone();
        Rc::new(move || {
            if em_andamento.get() {
                return;
            }
            em_andamento.set(true);
            let pill = pill.clone();
            let status = status.clone();
            let stop = stop.clone();
            let em_andamento = em_andamento.clone();
            run_async(&["--status"], move |s| {
                let (on, detail) = interpretar_status(&s);
                aplicar_status_ui(&pill, &status, &stop, on, &detail);
                em_andamento.set(false);
            });
        })
    };
    refresh();
    {
        let refresh = refresh.clone();
        let em_andamento = status_em_andamento.clone();
        stop.connect_clicked(move |_| {
            if em_andamento.get() {
                return;
            }
            em_andamento.set(true);
            let refresh = refresh.clone();
            let em_andamento = em_andamento.clone();
            run_async(&["--stop"], move |_| {
                em_andamento.set(false);
                refresh();
            });
        });
    }
    {
        let pill = pill.clone();
        let refresh = refresh.clone();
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
    model.add(&combo_conf(
        &montando,
        "Desligar o modelo parado",
        "Tempo sem uso antes de liberar memória da placa ou do processador. «Nunca» mantém o modelo carregado até você desligar ou mudar.",
        montar_combo_u32(idle_v, &IDLE_OPCOES, rotulo_idle_segundos),
        "idle_seconds",
    ));

    let nucleos = nucleos_disp();
    let threads_atual = threads_de(conf::get("threads").as_deref());
    let threads_lista = montar_combo_threads(threads_atual, nucleos);
    let threads_row = adw::ComboRow::new();
    threads_row.set_title("Threads do modelo");
    threads_row.set_subtitle("Automático usa metade dos núcleos (entre 2 e 8)");
    let gravar_threads = Rc::new(|v: &str| conf::set("threads", v));
    ligar_combo(&montando, &threads_row, threads_lista, gravar_threads);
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
    let dev_atual = conf::get("device").unwrap_or_else(|| "auto".into());
    let dev_preset: Vec<(&str, &str)> = dev_opts.clone();
    let device_lista = montar_combo_str(&dev_atual, &dev_preset, rotulo_chave_personalizado);
    let gravar_device = Rc::new(|v: &str| {
        conf::set("device", v);
        restart_ai();
    });
    ligar_combo(&montando, &device, device_lista, gravar_device);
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
