//! Funcionalidades: tudo o que o Clippit faz, como funciona e como usar.
//! Cada item abre para mostrar os passos e as teclas. Tem busca no topo.

use super::conf;
use super::style;
use adw::prelude::*;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::RefCell;
use std::rc::Rc;

struct Feature {
    titulo: &'static str,
    resumo: &'static str,
    teclas: &'static [&'static str],
    passos: &'static [&'static str],
}

const GRUPOS: &[(&str, &[Feature])] = &[
    ("Lançador", &[
        Feature {
            titulo: "Lançador",
            resumo: "Apps, arquivos, sites e comandos num lugar só",
            teclas: &["{lancador}"],
            passos: &[
                "Aperte {lancador} e digite o nome de um app, de um arquivo ou um site.",
                "Enter abre. {fechar} fecha. Clicar fora volta para a janela de trás sem perder o que você digitou.",
                "{voltar} (com o campo vazio) volta para o início.",
            ],
        },
        Feature {
            titulo: "Contas, conversões e atalhos com número",
            resumo: "Resolve na hora, sem abrir nada",
            teclas: &[],
            passos: &[
                "Contas: \"340 + 15%\", \"(1200 - 350) / 3\".",
                "Conversões: \"10 km em milhas\", \"2h30 em minutos\", \"100 °F em °C\".",
                "Com número: \"volume 40\", \"brilho 70\", \"timer 25\" (avisa em 25 minutos).",
            ],
        },
        Feature {
            titulo: "Controles e janelas",
            resumo: "Volume, brilho, Wi-Fi, Bluetooth, tema e a janela de trás",
            teclas: &[],
            passos: &[
                "Digite \"wi-fi\", \"bluetooth\", \"modo escuro\", \"não perturbe\" ou \"mudo\".",
                "Para a janela que estava aberta: \"esquerda\", \"direita\", \"maximizar\", \"centralizar\", \"outro monitor\".",
                "Sistema: \"bloquear\", \"suspender\", \"esvaziar lixeira\"; reiniciar e desligar pedem confirmação.",
            ],
        },
        Feature {
            titulo: "Emoji e símbolos",
            resumo: "Grade de emoji com busca em português",
            teclas: &["{emoji}", ":"],
            passos: &[
                "{emoji} abre a grade direto. Ou, no lançador, digite : e o nome (\":coração\", \":fogo\").",
                "Enter cola o emoji na janela de trás; {copiar} só copia. Os que você mais usa aparecem primeiro.",
                "{categoria} troca de categoria (com Shift volta); {fixar} fixa o emoji no topo.",
            ],
        },
        Feature {
            titulo: "Snippets (textos prontos)",
            resumo: "Um gatilho curto vira um texto inteiro, em qualquer campo",
            teclas: &["{snippets}", ";"],
            passos: &[
                "Em qualquer campo de texto, digite o gatilho (ex.: ;email) e ele vira o texto salvo.",
                "{snippets} abre a lista direto; no lançador, digitar ; faz o mesmo.",
                "Para criar: peça à IA (\"cria um snippet ;pix com a minha chave\"). Aceita {data}, {hora} e {area} (o que está copiado).",
            ],
        },
        Feature {
            titulo: "Ferramentas de desenvolvedor",
            resumo: "JSON, Base64, URL, hash, JWT… tudo local no lançador",
            teclas: &[">"],
            passos: &[
                "No lançador, digite > ou abra o comando Ferramentas de desenvolvedor.",
                "A ferramenta usa o texto depois do > ou a última cópia.",
                "Enter copia o resultado; {copiar} cola na janela de trás. JWT só mostra cabeçalho e corpo (não valida assinatura).",
            ],
        },
        Feature {
            titulo: "Navegador na busca",
            resumo: "Favoritos do Firefox e do Chromium na busca inicial (opt-in)",
            teclas: &[],
            passos: &[
                "Desligado por padrão: ligue abaixo se quiser ver favoritos (e opcionalmente histórico) ao buscar no lançador.",
                "Só leitura local, sem rede; URLs com senha ou parâmetros sensíveis são ignoradas.",
                "Não entra no histórico do Clippit nem na busca por significado.",
            ],
        },
    ]),
    ("Histórico do que você copia", &[
        Feature {
            titulo: "Histórico",
            resumo: "Tudo o que você copiou (textos, links, código e imagens)",
            teclas: &["{historico}"],
            passos: &[
                "{historico} abre o histórico em qualquer lugar. Digite para filtrar.",
                "Enter cola na janela de trás; {copiar} só copia.",
                "{fixar} fixa no topo (não some com o tempo); {apagar} apaga; {ampliar} amplia a prévia.",
            ],
        },
        Feature {
            titulo: "Transformar antes de colar",
            resumo: "MAIÚSCULAS, uma linha só, só os números e mais",
            teclas: &["{transformar}"],
            passos: &[
                "No histórico, escolha o item e aperte {transformar}.",
                "Escolha a transformação; o resultado é colado na janela de trás.",
            ],
        },
        Feature {
            titulo: "Histórico com cara de produto",
            resumo: "Origem, arquivos, cores, links, código com prévia e coleções",
            teclas: &["{menu_acoes}"],
            passos: &[
                "Cada item mostra de onde veio, tipo de conteúdo e prévia rica (links, código, cores, arquivos).",
                "Coleções: Hoje, Imagens, Links, Cores, Arquivos, Código, E-mails e apps que você mais usa.",
                "{menu_acoes} abre o painel de ações do item selecionado.",
            ],
        },
        Feature {
            titulo: "Cofre",
            resumo: "Textos secretos cifrados, fora do histórico copiável",
            teclas: &["{cofre}"],
            passos: &[
                "Guarde chaves de API, senhas e tokens; mover do histórico apaga o original de verdade.",
                "Não é criptografia do histórico inteiro; não guarda imagens; não impede malware com o cofre aberto.",
                "Trava sozinha após inatividade, ao bloquear a tela ou ao suspender.",
            ],
        },
        Feature {
            titulo: "Fila de colagem",
            resumo: "Coleta vários itens do histórico e cola na ordem",
            teclas: &["{fila_modo}", "{fila_proximo}", "{fila_adicionar}"],
            passos: &[
                "{fila_modo} liga o modo de coleta: cada cópia entra na fila em vez de colar na hora.",
                "{fila_adicionar} manda o item do histórico para a fila.",
                "{fila_proximo} cola o próximo da fila na janela de trás.",
            ],
        },
        Feature {
            titulo: "Busca por significado no histórico",
            resumo: "Acha cópias antigas pelo sentido, não só pela palavra exata",
            teclas: &[],
            passos: &[
                "No lançador, digite o que procura: entradas parecidas sobem mesmo sem o texto igual.",
                "Liga em Documentos → Histórico (precisa da IA e do modelo de busca). O índice guarda só números, nunca o texto copiado.",
            ],
        },
        Feature {
            titulo: "Prints pesquisáveis",
            resumo: "O texto dos prints e imagens copiadas é lido sozinho",
            teclas: &[],
            passos: &[
                "Copie ou tire um print: o Clippit lê o texto dele (OCR) no fundo.",
                "Depois é só procurar no histórico por uma palavra que estava na imagem.",
                "Liga, desliga e escolhe os idiomas em Geral → Imagens.",
            ],
        },
        Feature {
            titulo: "OCR por região",
            resumo: "Arraste na tela e copie o texto de um pedaço qualquer",
            teclas: &["{ocr_regiao}"],
            passos: &[
                "Desligado por padrão: ligue em Geral → Imagens (lê a tela só quando você pedir).",
                "{ocr_regiao} abre a sobreposição; arraste o retângulo. Esc cancela.",
                "O texto vai para a área de transferência; a imagem some na hora.",
                "Idiomas: os mesmos de Geral → Imagens (config.toml). Precisa do Tesseract instalado.",
            ],
        },
    ]),
    ("IA local", &[
        Feature {
            titulo: "Chat com a IA",
            resumo: "Por padrão roda no seu computador; a nuvem só com seu consentimento",
            teclas: &["{ia}"],
            passos: &[
                "{ia} abre o chat (ou digite ? no lançador).",
                "@ anexa um app, um arquivo ou um print; {ditado} fala a pergunta.",
                "{nova_conversa} começa outra conversa; {conversas} mostra as anteriores.",
                "{fechar} fecha o lançador e a IA segue respondendo em segundo plano (o GNOME avisa quando termina); {parar} interrompe a resposta.",
            ],
        },
        Feature {
            titulo: "O que a IA consegue fazer",
            resumo: "Ela usa ferramentas de verdade, não só conversa",
            teclas: &[],
            passos: &[
                "Internet: pesquisar, notícias, cotação, clima e ler páginas.",
                "Computador: abrir apps e sites, mexer nas janelas, volume, brilho, Wi-Fi, música, tema e modo de energia.",
                "Arquivos: achar, ler, organizar, juntar/separar PDF, converter e diminuir imagens, ver o que enche o disco.",
                "Trabalho: ver projetos no git, abrir projeto no Cursor, rodar build/teste no fundo e avisar quando acabar.",
                "Dia a dia: contas exatas, unidades, tradução, notas, lembretes, procurar no que você copiou e colar texto no campo.",
                "Na tela: \"o que diz esse erro?\" — ela tira um print e lê.",
            ],
        },
        Feature {
            titulo: "Comandos com confirmação",
            resumo: "Nada que muda o seu computador roda sem você ver",
            teclas: &["Enter"],
            passos: &[
                "Quando a IA precisa rodar algo que muda o sistema, ela mostra o comando e espera.",
                "Enter (ou Rodar) executa; escrever outra coisa cancela.",
                "Só leitura (ver memória, espaço, processos) roda direto.",
            ],
        },
        Feature {
            titulo: "Ações no texto selecionado",
            resumo: "Resumir, traduzir, explicar ou reescrever o que você selecionou",
            teclas: &["{acoes}"],
            passos: &[
                "Selecione um texto em qualquer app e aperte {acoes} (sem seleção, usa o que está copiado).",
                "Escolha: resumir, traduzir, explicar, mais formal, mais casual, mais curto ou responder.",
            ],
        },
        Feature {
            titulo: "Ditado",
            resumo: "Fale em vez de digitar",
            teclas: &["{ditado}"],
            passos: &["No chat da IA, aperte {ditado}, fale e aperte de novo. A voz vira texto no seu computador."],
        },
        Feature {
            titulo: "Ditado global",
            resumo: "Atalho de sistema: fala vira texto onde você estiver",
            teclas: &["{ditado_global}", "{ditar_ia}"],
            passos: &[
                "Ligue em Atalhos → Ditado global (desligado por padrão).",
                "{ditado_global}: grava até 90 s; aperte de novo para transcrever ou Esc para cancelar (o áudio é apagado).",
                "Por padrão cola no campo em foco; no modo IA (ou {ditar_ia}) vira pergunta no chat.",
            ],
        },
        Feature {
            titulo: "Perguntar aos documentos",
            resumo: "Respostas com trechos das suas pastas, tudo local",
            teclas: &[],
            passos: &[
                "No lançador, use “Perguntar aos documentos” ou o comando equivalente.",
                "Escolha as pastas e ligue o índice em Documentos no painel do Clippit.",
                "A busca é por significado; a resposta cita os arquivos de onde veio cada trecho.",
            ],
        },
    ]),
    ("Escrita", &[
        Feature {
            titulo: "Corretor em qualquer campo",
            resumo: "Um selo aparece ao lado do campo quando há algo a corrigir",
            teclas: &["{sugestoes}", "{aplicar}"],
            passos: &[
                "Escreva normalmente; o selo mostra quantas sugestões há.",
                "{sugestoes} abre as sugestões; {aplicar} aplica todas (Ctrl+S também, fora de editores).",
                "Ligar, desligar e onde rodar ficam na tela Corretor.",
            ],
        },
        Feature {
            titulo: "Aprende com você",
            resumo: "Trocas que você aceita viram automáticas",
            teclas: &[],
            passos: &[
                "Uma troca aceita duas vezes passa a sair sozinha.",
                "Palavras que você ignora (nomes, gírias) entram no seu dicionário.",
                "Dá para ver e apagar tudo na tela Assistente → Aprendizado.",
            ],
        },
        Feature {
            titulo: "Assistente de resposta",
            resumo: "Lê a conversa da janela (WhatsApp, Slack…) e sugere a resposta",
            teclas: &["{assistente}"],
            passos: &[
                "Com a conversa aberta, aperte {assistente}: aparecem 3 opções (curta, normal, completa).",
                "1, 2 ou 3 escolhe; Enter insere no campo; {ajuste} pede um ajuste (\"mais curta\").",
                "Contextos (tom, produtos, frete) ficam na tela Assistente.",
            ],
        },
    ]),
    ("Sistema", &[
        Feature {
            titulo: "Modo jogo",
            resumo: "Tira a IA da placa de vídeo para os jogos",
            teclas: &["{modo_jogo}"],
            passos: &[
                "Jogos abertos pela Steam, Proton ou Wine são detectados e a IA sai da placa sozinha.",
                "{modo_jogo} liga e desliga na mão. Os jogos já abrem na placa NVIDIA.",
            ],
        },
        Feature {
            titulo: "Doutor do Clippit",
            resumo: "Acha e corrige sozinho o que parar de funcionar",
            teclas: &[],
            passos: &[
                "A cada 2 minutos ele confere a extensão, o histórico, a IA, os dados e os atalhos.",
                "O que é seguro ele corrige e avisa com uma notificação.",
                "O resto vira uma sugestão no chat da IA, esperando o seu Rodar.",
                "Pergunte à IA \"o Clippit tá com algum problema?\" para um diagnóstico na hora.",
            ],
        },
        Feature {
            titulo: "Privacidade",
            resumo: "Local por padrão; nuvem só se você quiser",
            teclas: &[],
            passos: &[
                "Histórico, corretor, voz e leitura de imagens rodam no seu computador.",
                "A IA de chat e tarefas usa modelos locais por padrão; provedores na nuvem ficam em Provedores de IA (desligados até você ligar).",
                "A internet só é usada quando você pede (pesquisa, notícias, cotação, clima) ou quando escolhe um provedor na nuvem.",
                "Arquivos com senhas e chaves não são lidos pela IA.",
                "Dá para desligar a IA toda, ou só algumas funções, em Geral → Inteligência artificial.",
            ],
        },
    ]),
];

/// Troca {ia}, {lancador}… pelo atalho que o usuário configurou (Atalhos).
fn resolve(t: &str) -> String {
    let mut out = t.to_string();
    if out.contains("{historico}") {
        out = out.replace("{historico}", &history_key());
    }
    for (id, ..) in super::atalhos::all() {
        let tag = format!("{{{id}}}");
        if out.contains(&tag) {
            out = out.replace(&tag, &super::atalhos::pretty(&super::atalhos::current(id)));
        }
    }
    out
}

/// O atalho do histórico vem do GNOME (config.toml), não do corretor.conf.
fn history_key() -> String {
    let cfg = clippit_core::Config::load().unwrap_or_default();
    let m = match cfg.hotkeys.show_history_modifier.to_lowercase().as_str() {
        "ctrl" | "control" => "Ctrl".to_string(),
        "super" | "meta" => "Super".into(),
        "shift" => "Shift".into(),
        "alt" => "Alt".into(),
        o => o.to_string(),
    };
    format!("{m}+{}", cfg.hotkeys.show_history_key.to_uppercase())
}

type Live = Rc<RefCell<Vec<(gtk::Label, &'static str)>>>;

fn keycaps(keys: &[&'static str], live: &Live) -> gtk::Box {
    let b = gtk::Box::new(gtk::Orientation::Horizontal, 4);
    b.set_valign(gtk::Align::Center);
    for k in keys {
        let l = gtk::Label::new(Some(&resolve(k)));
        l.add_css_class("clip-key");
        live.borrow_mut().push((l.clone(), k));
        b.append(&l);
    }
    b
}

fn switch_conf(key: &'static str, default: bool) -> gtk::Switch {
    let sw = gtk::Switch::new();
    sw.set_active(conf::get_bool(key, default));
    sw.set_valign(gtk::Align::Center);
    sw.connect_active_notify(move |s| {
        conf::set(key, if s.is_active() { "true" } else { "false" });
    });
    sw
}

fn row_switch(title: &str, subtitle: &str, key: &'static str, default: bool) -> adw::ActionRow {
    let row = adw::ActionRow::new();
    row.set_title(title);
    row.set_subtitle(subtitle);
    let sw = switch_conf(key, default);
    row.add_suffix(&sw);
    row.set_activatable_widget(Some(&sw));
    row
}

pub fn create_page() -> gtk::Widget {
    let page = adw::PreferencesPage::new();
    // Textos com atalho: refeitos toda vez que a tela aparece (pega trocas feitas em Atalhos).
    let live: Live = Rc::new(RefCell::new(Vec::new()));

    let g_cofre = adw::PreferencesGroup::new();
    g_cofre.set_title(&t!("func.vault_group"));
    g_cofre.set_description(Some(&t!("func.vault_group_desc")));
    g_cofre.add(&row_switch(
        &t!("func.vault_title"),
        &t!("func.vault_desc"),
        "cofre",
        true,
    ));
    page.add(&g_cofre);

    let g_priv = adw::PreferencesGroup::new();
    g_priv.set_title(&t!("func.privacy_group"));
    g_priv.add(&row_switch(
        &t!("func.devtools_title"),
        &t!("func.devtools_desc"),
        "devtools",
        true,
    ));
    g_priv.add(&row_switch(
        &t!("func.navegador_busca_title"),
        &t!("func.navegador_busca_desc"),
        "navegador_busca",
        false,
    ));
    g_priv.add(&row_switch(
        &t!("func.navegador_historico_title"),
        &t!("func.navegador_historico_desc"),
        "navegador_historico",
        false,
    ));
    let aviso = gtk::Label::new(Some(&t!("func.navegador_privacy")));
    aviso.set_wrap(true);
    aviso.set_xalign(0.0);
    aviso.set_margin_start(18);
    aviso.set_margin_end(18);
    aviso.add_css_class("dim-label");
    g_priv.add(&aviso);
    page.add(&g_priv);

    // Busca
    let search_group = adw::PreferencesGroup::new();
    let search = gtk::SearchEntry::new();
    search.set_placeholder_text(Some("Procurar uma funcionalidade ou tecla…"));
    search.add_css_class("clip-search");
    search_group.add(&search);
    page.add(&search_group);

    let mut rows: Vec<(adw::ExpanderRow, String, usize)> = Vec::new();
    let mut groups: Vec<adw::PreferencesGroup> = Vec::new();
    for (gi, (grupo, features)) in GRUPOS.iter().enumerate() {
        let g = adw::PreferencesGroup::new();
        g.set_title(grupo);
        for f in *features {
            let row = adw::ExpanderRow::new();
            row.set_title(f.titulo);
            row.set_subtitle(f.resumo);
            // add_suffix só existe na libadwaita 1.4+; add_action põe à direita.
            let right = keycaps(f.teclas, &live);
            right.append(&style::seta_expansor(&row));
            row.add_action(&right);
            let body = gtk::Box::new(gtk::Orientation::Vertical, 6);
            body.set_margin_start(14);
            body.set_margin_end(14);
            body.set_margin_top(8);
            body.set_margin_bottom(12);
            for (i, p) in f.passos.iter().enumerate() {
                let line = gtk::Box::new(gtk::Orientation::Horizontal, 10);
                let n = gtk::Label::new(Some(&format!("{}", i + 1)));
                n.add_css_class("clip-step");
                n.set_valign(gtk::Align::Start);
                let t = gtk::Label::new(Some(&resolve(p)));
                live.borrow_mut().push((t.clone(), p));
                t.set_wrap(true);
                t.set_xalign(0.0);
                t.set_hexpand(true);
                t.add_css_class("clip-step-text");
                line.append(&n);
                line.append(&t);
                body.append(&line);
            }
            let holder = gtk::ListBoxRow::new();
            holder.set_activatable(false);
            holder.set_selectable(false);
            holder.set_child(Some(&body));
            row.add_row(&holder);
            let hay = format!(
                "{} {} {} {}",
                f.titulo,
                f.resumo,
                f.teclas.join(" "),
                f.passos.join(" ")
            )
            .to_lowercase();
            g.add(&row);
            rows.push((row, hay, gi));
        }
        page.add(&g);
        groups.push(g);
    }

    search.connect_search_changed(move |s| {
        let q = s.text().to_lowercase();
        let words: Vec<&str> = q.split_whitespace().collect();
        let mut any = vec![false; groups.len()];
        for (row, hay, gi) in &rows {
            let show = words.iter().all(|w| hay.contains(w));
            row.set_visible(show);
            row.set_expanded(show && !words.is_empty());
            any[*gi] |= show;
        }
        for (g, show) in groups.iter().zip(any) {
            g.set_visible(show);
        }
    });

    page.connect_map(move |_| {
        for (label, template) in live.borrow().iter() {
            label.set_text(&resolve(template));
        }
    });

    page.upcast()
}
