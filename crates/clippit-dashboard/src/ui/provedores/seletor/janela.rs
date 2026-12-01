//! A janela "Escolher modelo": o provedor, a busca, a lista e o que fazer com o modelo escolhido.
//!
//! A lista inteira do provedor vem de uma vez do `clippit-correct --provedor-modelos` e é filtrada e
//! ordenada aqui mesmo: buscar, ligar um filtro ou trocar a ordem é instantâneo, sem chamar o backend.

use super::super::dialogos::consentir_nuvem;
use super::super::sem_resposta;
use super::agente::{
    normalizar_acesso, normalizar_modo, CHAVE_ACESSO, CHAVE_AGENTE_COMPLETO, CHAVE_MODO,
};
use super::agente_ui::ControleAgente;
use super::aplicar::{self, decisao, linha_detalhes_usado_em, selo_lista, tarefas_no_modelo};
use super::detalhes::{Cenario, Detalhes};
use super::esforco::Esforco;
use super::lista::Lista;
use super::modelo::{aviso_da_lista, lista_do_json, resumo, Colunas, Filtros, Modelo, Ordem};
use super::montagem::{barra, definir_ordens, estados, Barra, Estados};
use super::provedor::{indice_inicial, itens, so_rapidos, ItemProvedor};
use super::tarefas::{self, LinhaTarefa, Tarefa};
use super::usar_em::rodape_multi;
use crate::ui::backend::{restart_ai, run_async};
use crate::ui::conf;
use crate::ui::esforco::{chave as chave_do_esforco, nivel_inicial, Uso};
use crate::ui::ia_ref::{argv_provedor_modelos, parse_json_resposta, TAREFAS};
use crate::ui::kit::ajustes;
use crate::ui::kit::dialogos;
use crate::ui::kit::nav::{self, Destino};
use adw::prelude::*;
use gtk::glib;
use gtk::prelude::*;
use libadwaita as adw;
use rust_i18n::t;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;
use std::rc::Weak;

/// Como o seletor foi aberto.
pub struct Entrada {
    pub parent: Option<gtk::Window>,
    /// Abre já neste provedor (o "Escolher modelos…" de uma linha da página Provedores).
    pub provedor: Option<String>,
    /// A tarefa que pediu o seletor (a linha da página Modelos de IA).
    pub tarefa: Option<String>,
    /// Chamada com `true` depois que o modelo foi gravado.
    pub ao_terminar: Rc<dyn Fn(bool)>,
}

/// O que a janela sabe da última resposta do backend.
struct Dados {
    provedores: Vec<ItemProvedor>,
    modelos: Vec<Modelo>,
    colunas: Colunas,
    linhas_tarefa: Vec<LinhaTarefa>,
    /// As ordens do menu "Ordenar", na mesma ordem dele.
    ordens: Vec<Ordem>,
}

impl Dados {
    fn novo() -> Dados {
        Dados {
            provedores: Vec::new(),
            modelos: Vec::new(),
            colunas: Colunas::default(),
            linhas_tarefa: Vec::new(),
            ordens: Ordem::disponiveis(Colunas::default()),
        }
    }
}

pub(crate) struct Janela {
    win: adw::Window,
    pub(crate) barra: Barra,
    aviso: gtk::Label,
    aviso_nuvem: gtk::Button,
    pilha: gtk::Stack,
    estados: Estados,
    pub(crate) lista: Lista,
    /// A coluna da direita: os detalhes do modelo e, embaixo, o nível de esforço dele.
    coluna: gtk::Box,
    detalhes: Detalhes,
    esforco: Esforco,
    rodape: super::usar_em::RodapeMulti,
    agente: Rc<ControleAgente>,
    dados: RefCell<Dados>,
    /// O último modelo que ficou selecionado nesta lista. Uma busca ou um filtro pode escondê-lo (e a
    /// seleção some junto): ele volta selecionado assim que a lista voltar a mostrá-lo.
    escolhido: RefCell<Option<String>>,
    /// Para quem é o menu de esforço agora: (provedor, modelo, tarefa). Ele só é refeito quando isso
    /// muda; senão cada atualização da janela apagaria a escolha da pessoa.
    esforco_de: RefCell<Option<(String, String, &'static str)>>,
    /// Só remonta o cartão do agente quando o provedor ou o chat marcado mudam.
    agente_de: RefCell<Option<(String, bool)>>,
    /// O último nível que a pessoa escolheu neste provedor. O próximo modelo abre nele (se o aceitar):
    /// dá para comparar modelos sem refazer a escolha a cada um.
    lembrado: RefCell<Option<String>>,
    /// Ligado enquanto o código mexe nos menus e nos filtros: os avisos de "mudou" não valem.
    montando: Cell<bool>,
    /// Cada carga ganha um número: a resposta de uma carga antiga não pode entrar na lista da nova.
    geracao: Cell<u32>,
    entrada: Entrada,
}

fn rotulo_botao_fechar(hb: &gtk::Widget) {
    let fechar = t!("dash.seletor.fechar");
    let mut child = hb.first_child();
    while let Some(c) = child {
        if let Ok(btn) = c.clone().downcast::<gtk::Button>() {
            if btn.icon_name().as_deref() == Some("window-close-symbolic") {
                btn.set_tooltip_text(Some(&fechar));
                btn.update_property(&[gtk::accessible::Property::Label(fechar.as_ref())]);
                return;
            }
        }
        child = c.next_sibling();
    }
}

/// Monta a janela sem apresentá-la (QA visual e testes).
pub(crate) fn construir(entrada: Entrada) -> (adw::Window, Rc<Janela>) {
    let janela = Janela::nova(entrada);
    janela.ligar();
    let dona = RefCell::new(Some(janela.clone()));
    janela.win.connect_close_request(move |_| {
        dona.borrow_mut().take();
        glib::Propagation::Proceed
    });
    (janela.win.clone(), janela)
}

/// Preenche a janela com dados fictícios (QA visual, sem rede).
#[cfg_attr(not(test), allow(dead_code))]
pub(crate) fn popular_fixture(janela: &Rc<Janela>, provedores: Value, modelos: Value) {
    janela.montando.set(true);
    janela.receber_provedores(provedores);
    janela.montando.set(false);
    janela.receber_modelos(modelos);
}

pub fn abrir(entrada: Entrada) {
    let (win, janela) = construir(entrada);
    win.present();
    janela.barra.busca.grab_focus();
    janela.carregar_provedores();
}

/// Um clique, uma tecla ou uma mudança de menu chama um método da janela, se ela ainda existir.
fn chamar<W: ?Sized>(fraco: &Weak<Janela>, f: fn(&Rc<Janela>)) -> impl Fn(&W) + 'static {
    let fraco = fraco.clone();
    move |_| {
        if let Some(j) = fraco.upgrade() {
            f(&j);
        }
    }
}

fn chamar0(fraco: &Weak<Janela>, f: fn(&Rc<Janela>)) -> impl Fn() + 'static {
    let fraco = fraco.clone();
    move || {
        if let Some(j) = fraco.upgrade() {
            f(&j);
        }
    }
}

impl Janela {
    fn nova(entrada: Entrada) -> Rc<Janela> {
        let win = adw::Window::new();
        win.set_title(Some(&t!("dash.seletor.titulo")));
        // Alta o bastante para os três cartões da direita aparecerem inteiros; numa tela menor o gerenciador
        // de janelas encolhe, e a coluna rola.
        win.set_default_size(980, 860);
        win.set_size_request(720, 520);
        win.set_modal(true);
        win.add_css_class("clippit-dashboard");
        if let Some(pai) = entrada.parent.as_ref() {
            win.set_transient_for(Some(pai));
        }

        let barra = barra();
        let aviso = gtk::Label::new(None);
        aviso.add_css_class("clip-aviso");
        aviso.set_wrap(true);
        aviso.set_xalign(0.0);
        aviso.set_hexpand(true);
        let aviso_nuvem = super::super::widgets::botao(&t!("dash.seletor.abrir_nuvem"));
        aviso_nuvem.set_visible(false);
        aviso_nuvem.set_valign(gtk::Align::Start);
        let aviso_linha = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        aviso_linha.set_margin_start(16);
        aviso_linha.set_margin_end(16);
        aviso_linha.set_margin_bottom(10);
        aviso_linha.set_visible(false);
        aviso_linha.append(&aviso);
        aviso_linha.append(&aviso_nuvem);

        let estados = estados();
        let lista = Lista::nova();
        let pilha = gtk::Stack::new();
        pilha.add_named(&estados.carregando, Some("carregando"));
        pilha.add_named(&estados.mensagem, Some("mensagem"));
        pilha.add_named(&lista.raiz, Some("lista"));
        let cartao = gtk::Box::new(gtk::Orientation::Vertical, 0);
        cartao.add_css_class("clip-card");
        cartao.set_overflow(gtk::Overflow::Hidden);
        cartao.set_hexpand(true);
        cartao.append(&pilha);
        let detalhes = Detalhes::novo();
        let esforco = Esforco::novo();
        // Os três cartões (detalhes, esforço e acesso do agente) ficam um sobre o outro, cada um do tamanho
        // do que tem a dizer, e a coluna inteira rola quando a janela é baixa. O esforço só aparece para o
        // modelo que tem essa escolha e o acesso só para os programas (Codex, Claude Code).
        let coluna = gtk::Box::new(gtk::Orientation::Vertical, 12);
        coluna.set_hexpand(false);
        coluna.append(&detalhes.raiz);
        coluna.append(&esforco.raiz);
        let agente = ControleAgente::novo();
        coluna.append(&agente.raiz);
        // Largura fixa, a dos cartões: a lista de modelos, ao lado, é quem ocupa o resto da janela.
        let rolagem_coluna = gtk::ScrolledWindow::new();
        rolagem_coluna.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        rolagem_coluna.set_min_content_width(300);
        rolagem_coluna.set_max_content_width(300);
        rolagem_coluna.set_hexpand(false);
        rolagem_coluna.set_vexpand(true);
        rolagem_coluna.set_child(Some(&coluna));
        let centro = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        centro.set_margin_start(16);
        centro.set_margin_end(16);
        centro.set_margin_bottom(12);
        centro.set_vexpand(true);
        centro.append(&cartao);
        centro.append(&rolagem_coluna);

        let rodape = rodape_multi();

        let raiz = gtk::Box::new(gtk::Orientation::Vertical, 0);
        let cabecalho = adw::HeaderBar::new();
        if entrada.tarefa.as_deref() == Some("corretor") {
            cabecalho.set_title_widget(Some(&adw::WindowTitle::new(
                &t!("dash.seletor.titulo_corretor"),
                &t!("dash.seletor.subtitulo_corretor"),
            )));
        }
        cabecalho.connect_realize(|hb| rotulo_botao_fechar(hb.upcast_ref()));
        raiz.append(&cabecalho);
        raiz.append(&barra.raiz);
        raiz.append(&aviso_linha);
        raiz.append(&centro);
        raiz.append(&rodape.raiz);
        win.set_content(Some(&raiz));

        Rc::new(Janela {
            win,
            barra,
            aviso,
            aviso_nuvem,
            pilha,
            estados,
            lista,
            coluna,
            detalhes,
            esforco,
            rodape,
            agente,
            dados: RefCell::new(Dados::novo()),
            escolhido: RefCell::new(None),
            esforco_de: RefCell::new(None),
            agente_de: RefCell::new(None),
            lembrado: RefCell::new(None),
            montando: Cell::new(false),
            geracao: Cell::new(0),
            entrada,
        })
    }

    fn ligar(self: &Rc<Self>) {
        let fraco = Rc::downgrade(self);
        let b = &self.barra;
        b.provedor
            .connect_selected_notify(chamar(&fraco, Janela::provedor_mudou));
        b.ordem
            .connect_selected_notify(chamar(&fraco, Janela::filtro_mudou));
        for chip in [&b.gratis, &b.tools, &b.visao] {
            chip.connect_toggled(chamar(&fraco, Janela::filtro_mudou));
        }
        b.busca
            .connect_search_changed(chamar(&fraco, Janela::filtro_mudou));
        // Enter ou seta para baixo na busca: segue para a lista. O `next-match` da busca só atende Ctrl+G,
        // e sem isto a seta para baixo levaria o foco ao primeiro botão que estivesse abaixo dela.
        b.busca
            .connect_activate(chamar(&fraco, |j: &Rc<Janela>| j.lista.focar()));
        let seta = gtk::EventControllerKey::new();
        seta.set_propagation_phase(gtk::PropagationPhase::Capture);
        seta.connect_key_pressed({
            let fraco = fraco.clone();
            move |_, tecla, _, _| {
                if !matches!(tecla, gtk::gdk::Key::Down | gtk::gdk::Key::KP_Down) {
                    return glib::Propagation::Proceed;
                }
                if let Some(janela) = fraco.upgrade() {
                    janela.lista.focar();
                }
                glib::Propagation::Stop
            }
        });
        b.busca.add_controller(seta);
        // Esc limpa a busca; com ela já vazia, fecha a janela.
        b.busca.connect_stop_search({
            let win = self.win.clone();
            move |busca| {
                if busca.text().is_empty() {
                    win.close();
                } else {
                    busca.set_text("");
                }
            }
        });
        b.atualizar
            .connect_clicked(chamar(&fraco, |j: &Rc<Janela>| j.carregar_modelos(true)));

        self.lista
            .ao_selecionar(chamar0(&fraco, Janela::atualizar_painel));
        self.lista.ao_ativar(chamar0(&fraco, Janela::usar));
        self.esforco
            .ao_mudar(chamar0(&fraco, Janela::esforco_mudou));
        self.rodape
            .usar
            .connect_clicked(chamar(&fraco, Janela::usar));
        self.rodape.cancelar.connect_clicked({
            let win = self.win.clone();
            move |_| win.close()
        });
        self.estados
            .tentar
            .connect_clicked(chamar(&fraco, Janela::tentar_de_novo));
        self.estados
            .limpar
            .connect_clicked(chamar(&fraco, Janela::limpar_filtros));
        let ir_nuvem: Rc<dyn Fn()> = Rc::new({
            let win = self.win.clone();
            move || {
                win.close();
                nav::ir_para(Destino::IaNuvem);
            }
        });
        self.estados.nuvem.connect_clicked({
            let ir = ir_nuvem.clone();
            move |_| ir()
        });
        self.aviso_nuvem.connect_clicked({
            let ir = ir_nuvem.clone();
            move |_| ir()
        });

        let teclas = gtk::EventControllerKey::new();
        teclas.connect_key_pressed({
            let win = self.win.clone();
            move |_, tecla, _, _| {
                if tecla == gtk::gdk::Key::Escape {
                    win.close();
                    glib::Propagation::Stop
                } else {
                    glib::Propagation::Proceed
                }
            }
        });
        self.win.add_controller(teclas);

        let fraco_agente = Rc::downgrade(self);
        self.agente.ligar(
            Rc::new(move || {
                if let Some(j) = fraco_agente.upgrade() {
                    j.atualizar_painel();
                }
            }),
            self.win.clone().upcast(),
        );
    }

    // ---- O que está selecionado

    fn provedor_atual(&self) -> Option<ItemProvedor> {
        let posicao = self.barra.provedor.selected() as usize;
        self.dados.borrow().provedores.get(posicao).cloned()
    }

    fn tarefas_marcadas(&self) -> Vec<Tarefa> {
        let ids = self.rodape.usar_em.marcadas();
        let linhas = &self.dados.borrow().linhas_tarefa;
        ids.iter()
            .filter_map(|id| linhas.iter().find(|l| l.tarefa.0 == id).map(|l| l.tarefa))
            .collect()
    }

    /// Uma tarefa para avisos no painel (a primeira marcada, ou chat).
    fn tarefa_para_avisos(&self) -> Option<Tarefa> {
        self.tarefas_marcadas().into_iter().next().or_else(|| {
            self.dados
                .borrow()
                .linhas_tarefa
                .iter()
                .find(|l| l.tarefa.0 == "chat")
                .map(|l| l.tarefa)
        })
    }

    /// Aberto a partir da linha do Corretor na página Modelos.
    fn para_o_corretor(&self) -> bool {
        self.entrada.tarefa.as_deref() == Some("corretor")
    }

    fn chat_marcado(&self) -> bool {
        self.rodape.usar_em.marcadas().iter().any(|id| id == "chat")
    }

    fn ordem_atual(&self) -> Ordem {
        let posicao = self.barra.ordem.selected() as usize;
        let dados = self.dados.borrow();
        dados.ordens.get(posicao).copied().unwrap_or(Ordem::DaLista)
    }

    fn mapa_uso_no_provedor(&self, provedor_id: &str) -> HashMap<String, String> {
        let le = |chave: &str| conf::get(chave);
        let mut por_modelo: HashMap<String, Vec<String>> = HashMap::new();
        for (id, chave) in crate::ui::ia_ref::TAREFAS {
            if let Some((p, modelo)) = tarefas::em_uso(&le(chave).unwrap_or_default()) {
                if p == provedor_id {
                    let nome = crate::ui::ia_ref::nome_tarefa(id);
                    por_modelo.entry(modelo).or_default().push(nome);
                }
            }
        }
        por_modelo
            .into_iter()
            .map(|(id, nomes)| (id, selo_lista(&nomes)))
            .collect()
    }

    fn chip_ligado(chip: &gtk::ToggleButton) -> bool {
        chip.is_visible() && chip.is_active()
    }

    // ---- Carregar

    fn carregar_provedores(self: &Rc<Self>) {
        self.mostrar_carregando(&t!("dash.seletor.carregando_provedores"));
        let fraco = Rc::downgrade(self);
        run_async(&["--provedores"], move |saida| {
            if let Some(j) = fraco.upgrade() {
                j.receber_provedores(parse_json_resposta(&saida));
            }
        });
    }

    fn receber_provedores(self: &Rc<Self>, resposta: Value) {
        let mut todos = itens(&resposta);
        // Escolhendo para o Corretor, os provedores lentos nem entram no menu.
        if self.para_o_corretor() {
            todos = so_rapidos(todos);
        }
        if todos.is_empty() {
            let texto = if resposta.is_null() {
                sem_resposta().to_string()
            } else {
                t!("dash.seletor.nenhum_provedor_configurado").into_owned()
            };
            self.mostrar_mensagem(
                &t!("dash.seletor.erro_listar_provedores"),
                &texto,
                true,
                false,
                false,
            );
            return;
        }
        // O provedor de onde a pessoa veio; senão o do modelo que a tarefa usa hoje.
        let da_tarefa = self
            .entrada
            .tarefa
            .as_deref()
            .and_then(|id| TAREFAS.iter().find(|t| t.0 == id))
            .and_then(|t| conf::get(t.1))
            .and_then(|valor| tarefas::em_uso(&valor).map(|(provedor, _)| provedor));
        let preferido = self.entrada.provedor.clone().or(da_tarefa);
        let inicial = indice_inicial(&todos, preferido.as_deref());

        let objetos: Vec<glib::BoxedAnyObject> = todos
            .iter()
            .cloned()
            .map(glib::BoxedAnyObject::new)
            .collect();
        self.dados.borrow_mut().provedores = todos;
        self.montando.set(true);
        let loja = &self.barra.provedores;
        loja.splice(0, loja.n_items(), &objetos);
        self.barra.provedor.set_selected(inicial as u32);
        self.montando.set(false);
        self.provedor_mudou();
    }

    /// Trocou de provedor (ou acabou de saber quais são): zera os filtros e carrega a lista dele.
    fn provedor_mudou(self: &Rc<Self>) {
        if self.montando.get() || self.provedor_atual().is_none() {
            return;
        }
        self.montando.set(true);
        for chip in [&self.barra.gratis, &self.barra.tools, &self.barra.visao] {
            chip.set_active(false);
        }
        self.montando.set(false);
        // Os níveis de um provedor não são os de outro: o que a pessoa escolheu lá não vale aqui.
        self.lembrado.borrow_mut().take();
        *self.agente_de.borrow_mut() = None;
        self.refazer_tarefas();
        self.carregar_modelos(false);
    }

    /// Menu "Usar em" (várias tarefas; Corretor visível mas desligado se o provedor for lento).
    fn refazer_tarefas(self: &Rc<Self>) {
        let Some(item) = self.provedor_atual() else {
            return;
        };
        let linhas = tarefas::linhas(true, item.rapido);
        let anterior = self.entrada.tarefa.as_deref();
        let marcadas = tarefas::selecao_inicial(&linhas, anterior);
        self.dados.borrow_mut().linhas_tarefa = linhas;
        self.rodape
            .usar_em
            .montar(&self.dados.borrow().linhas_tarefa, &marcadas);
        let fraco = Rc::downgrade(self);
        self.rodape
            .usar_em
            .ligar_mudanca_apos_montar(Rc::new(move || {
                if let Some(j) = fraco.upgrade() {
                    j.rodape.usar_em.atualizar_rotulo();
                    j.atualizar_painel();
                }
            }));
    }

    fn carregar_modelos(self: &Rc<Self>, atualizar: bool) {
        let Some(item) = self.provedor_atual() else {
            return;
        };
        self.geracao.set(self.geracao.get().wrapping_add(1));
        let minha = self.geracao.get();
        self.barra.atualizar.set_sensitive(false);
        if let Some(linha) = self.aviso.parent().and_downcast::<gtk::Box>() {
            linha.set_visible(false);
        }
        self.aviso_nuvem.set_visible(false);
        // Os filtros voltam quando a lista chegar e se souber quais ela comporta.
        for chip in [&self.barra.gratis, &self.barra.tools, &self.barra.visao] {
            chip.set_visible(false);
        }
        self.dados.borrow_mut().modelos.clear();
        self.escolhido.borrow_mut().take();
        self.lista.preencher(&[], None);
        self.mostrar_carregando(&t!("dash.seletor.carregando_modelos"));
        self.barra.contador.set_text("");
        self.atualizar_painel();

        let argv = argv_provedor_modelos(&item.id, false, false, false, None, atualizar);
        let args: Vec<&str> = argv.iter().map(String::as_str).collect();
        let fraco = Rc::downgrade(self);
        run_async(&args, move |saida| {
            if let Some(j) = fraco.upgrade() {
                if j.geracao.get() == minha {
                    j.receber_modelos(parse_json_resposta(&saida));
                }
            }
        });
    }

    fn receber_modelos(self: &Rc<Self>, resposta: Value) {
        self.barra.atualizar.set_sensitive(true);
        let Some(item) = self.provedor_atual() else {
            return;
        };
        if resposta.is_null() {
            self.mostrar_mensagem(
                &t!("dash.seletor.erro_listar_modelos"),
                sem_resposta(),
                true,
                false,
                self.provedor_atual().is_some_and(|p| !p.pronto()),
            );
            return;
        }
        let modelos = lista_do_json(&resposta);
        let aviso = aviso_da_lista(item.impedimento().as_deref(), &resposta);
        if modelos.is_empty() {
            let texto = if aviso.is_empty() {
                t!("dash.seletor.nenhum_modelo_provedor").into_owned()
            } else {
                aviso
            };
            self.mostrar_mensagem(
                &t!("dash.seletor.nenhum_modelo_escolher"),
                &texto,
                true,
                false,
                !item.pronto(),
            );
            return;
        }

        let colunas = Colunas::de(&modelos);
        let ordens = Ordem::disponiveis(colunas);
        let anterior = self.ordem_atual();
        {
            let mut dados = self.dados.borrow_mut();
            dados.colunas = colunas;
            dados.modelos = modelos;
            dados.ordens = ordens.clone();
        }
        self.aviso.set_text(&aviso);
        let mostrar_aviso = !aviso.is_empty();
        let precisa_nuvem = !item.pronto();
        if let Some(linha) = self.aviso.parent().and_downcast::<gtk::Box>() {
            linha.set_visible(mostrar_aviso || precisa_nuvem);
        }
        self.aviso.set_visible(mostrar_aviso);
        self.aviso_nuvem.set_visible(precisa_nuvem);

        // Só os filtros e as ordens que este provedor sabe responder.
        self.montando.set(true);
        for (chip, existe) in [
            (&self.barra.gratis, colunas.gratis),
            (&self.barra.tools, colunas.tools),
            (&self.barra.visao, colunas.visao),
        ] {
            chip.set_visible(existe);
            if !existe {
                chip.set_active(false);
            }
        }
        definir_ordens(&self.barra.ordem, &ordens, anterior);
        self.montando.set(false);

        self.refiltrar(true);
        // Abre com o modelo que a tarefa usa hoje já selecionado e à vista.
        if let Some((_, id)) = self
            .entrada
            .tarefa
            .as_deref()
            .and_then(|tid| {
                crate::ui::ia_ref::TAREFAS
                    .iter()
                    .find(|(id, _)| *id == tid)
                    .and_then(|(_, chave)| conf::get(chave))
            })
            .and_then(|v| tarefas::em_uso(&v))
            .filter(|(p, _)| self.provedor_atual().is_some_and(|i| i.id == *p))
        {
            self.lista.selecionar(&id);
        }
        self.atualizar_painel();
    }

    // ---- Filtrar

    fn filtro_mudou(self: &Rc<Self>) {
        if !self.montando.get() {
            self.refiltrar(true);
        }
    }

    fn limpar_filtros(self: &Rc<Self>) {
        self.montando.set(true);
        self.barra.busca.set_text("");
        for chip in [&self.barra.gratis, &self.barra.tools, &self.barra.visao] {
            chip.set_active(false);
        }
        self.montando.set(false);
        self.refiltrar(true);
    }

    fn tentar_de_novo(self: &Rc<Self>) {
        if self.dados.borrow().provedores.is_empty() {
            self.carregar_provedores();
        } else {
            self.carregar_modelos(true);
        }
    }

    /// QA visual: força a busca/filtros atuais na lista.
    pub(crate) fn refiltrar_qa(self: &Rc<Self>) {
        self.refiltrar(true);
    }

    /// Aplica a busca, os filtros e a ordem à lista que o provedor mandou. `voltar_ao_topo`: o que a
    /// pessoa vê mudou (outra busca, outro filtro, outra ordem), e a lista recomeça pelo primeiro.
    fn refiltrar(self: &Rc<Self>, voltar_ao_topo: bool) {
        if self.dados.borrow().modelos.is_empty() {
            return; // ainda carregando (ou o provedor não tem modelos): nada a filtrar
        }
        let filtros = Filtros::novo(
            self.barra.busca.text().as_str(),
            Self::chip_ligado(&self.barra.gratis),
            Self::chip_ligado(&self.barra.tools),
            Self::chip_ligado(&self.barra.visao),
        );
        let ordem = self.ordem_atual();
        let (visiveis, total, colunas) = {
            let dados = self.dados.borrow();
            let mut visiveis: Vec<Modelo> = dados
                .modelos
                .iter()
                .filter(|m| filtros.aceita(m))
                .cloned()
                .collect();
            visiveis.sort_by(|a, b| ordem.comparar(a, b));
            (visiveis, dados.modelos.len(), dados.colunas)
        };

        // A seleção some quando a busca ou um filtro esconde o modelo. Ele volta selecionado (e à vista)
        // assim que a lista voltar a mostrá-lo.
        let atual = self.lista.selecionado().map(|m| m.id);
        let de_volta = match atual {
            Some(_) => None,
            None => self.escolhido.borrow().clone(),
        };
        let mantido = atual.or_else(|| de_volta.clone());
        self.lista.definir_colunas(colunas);
        if let Some(item) = self.provedor_atual() {
            self.lista
                .definir_em_uso_mapa(self.mapa_uso_no_provedor(&item.id));
        }
        self.lista.preencher(&visiveis, mantido.as_deref());
        if voltar_ao_topo {
            self.lista.ir_ao_topo();
        }
        if let Some(id) = de_volta {
            self.lista.selecionar(&id);
        }

        let mut contador = resumo(visiveis.len() as u32, total as u32);
        if colunas.preco {
            contador.push_str(&t!("dash.seletor.contador_precos_sufixo"));
        }
        self.barra.contador.set_text(&contador);

        if visiveis.is_empty() {
            self.mostrar_mensagem(
                &t!("dash.seletor.filtro_vazio_titulo"),
                &t!("dash.seletor.filtro_vazio_texto"),
                false,
                !filtros.vazio(),
                false,
            );
        } else {
            self.mostrar_lista();
        }
        self.atualizar_painel();
    }

    // ---- O que a janela mostra

    fn mostrar_lista(&self) {
        self.estados.nuvem.set_visible(false);
        self.pilha.set_visible_child_name("lista");
        self.coluna.set_visible(true);
    }

    fn mostrar_carregando(&self, texto: &str) {
        self.estados.nuvem.set_visible(false);
        self.estados.texto_carregando.set_text(texto);
        self.pilha.set_visible_child_name("carregando");
        self.coluna.set_visible(false);
    }

    fn mostrar_mensagem(
        &self,
        titulo: &str,
        texto: &str,
        tentar: bool,
        limpar: bool,
        mostrar_nuvem: bool,
    ) {
        self.estados.titulo.set_text(titulo);
        self.estados.texto.set_text(texto);
        self.estados.tentar.set_visible(tentar);
        self.estados.limpar.set_visible(limpar);
        self.estados.nuvem.set_visible(mostrar_nuvem);
        self.pilha.set_visible_child_name("mensagem");
        self.coluna.set_visible(false);
    }

    /// Os detalhes do modelo selecionado, o nível de esforço dele, o que a tarefa usa hoje e se dá para
    /// usar este.
    fn atualizar_painel(self: &Rc<Self>) {
        let Some(item) = self.provedor_atual() else {
            self.rodape.usar.set_sensitive(false);
            self.montar_esforco(None, None, Uso::Outro, None);
            self.agente
                .definir(None, "perguntar", super::agente::MODO_CONVERSA, "");
            return;
        };
        let tarefa_aviso = self.tarefa_para_avisos();
        let marcadas = self.tarefas_marcadas();
        let modelo = self.lista.selecionado();
        if let Some(m) = &modelo {
            *self.escolhido.borrow_mut() = Some(m.id.clone());
        }

        let le: &aplicar::LeConf = &|chave| conf::get(chave);
        let nomes_uso = modelo
            .as_ref()
            .map(|m| tarefas_no_modelo(&item.id, &m.id, le))
            .unwrap_or_default();
        let em_uso_alguma = !nomes_uso.is_empty();
        let cenario = modelo.as_ref().and_then(|m| {
            tarefa_aviso.map(|tarefa| Cenario {
                colunas: self.dados.borrow().colunas,
                em_uso: em_uso_alguma
                    && marcadas.iter().any(|t| {
                        tarefas::em_uso(&conf::get(t.1).unwrap_or_default())
                            .is_some_and(|(p, mid)| p == item.id && mid == m.id)
                    }),
                usado_em: linha_detalhes_usado_em(
                    &nomes_uso.iter().map(|s| s as &str).collect::<Vec<_>>(),
                ),
                avisos: tarefas::avisos(tarefa.0, item.nuvem, m, item.tem_agente()),
            })
        });
        self.detalhes.mostrar(modelo.as_ref(), cenario.as_ref());

        let esforco_ref: Option<String> = marcadas.first().and_then(|t| {
            conf::get(&chave_do_esforco(t.0))
                .map(|v| v.trim().to_string())
                .filter(|v| !v.is_empty())
        });
        let em_uso_unico = marcadas.len() == 1
            && modelo.as_ref().zip(marcadas.first()).is_some_and(|(m, t)| {
                tarefas::em_uso(&conf::get(t.1).unwrap_or_default())
                    .is_some_and(|(p, id)| p == item.id && id == m.id)
            });
        let de_quem = modelo
            .as_ref()
            .zip(marcadas.first())
            .map(|(m, t)| (item.id.clone(), m.id.clone(), t.0));
        let uso = if em_uso_unico {
            Uso::Este(esforco_ref.as_deref())
        } else {
            Uso::Outro
        };
        self.montar_esforco(de_quem, modelo.as_ref(), uso, Some(&item));

        let tem_menu = modelo.as_ref().is_some_and(|m| !m.esforcos.is_empty());
        let escolhido = self.esforco.escolhido();
        let impedimento = item.impedimento().map(|s| s.to_string());
        let chat_marcado = self.chat_marcado();
        let mostrar_agente = chat_marcado && item.agente.is_some();
        let agente_chave = (item.id.clone(), mostrar_agente);
        if *self.agente_de.borrow() != Some(agente_chave.clone()) {
            if mostrar_agente {
                if let Some(ag) = &item.agente {
                    let acesso = normalizar_acesso(ag, conf::get(CHAVE_ACESSO).as_deref());
                    let modo = normalizar_modo(ag, conf::get(CHAVE_MODO).as_deref());
                    let nome = crate::ui::ia_ref::nome_provedor_curto(&item.id);
                    self.agente.definir(Some(ag), &acesso, &modo, &nome);
                }
            } else {
                self.agente
                    .definir(None, "perguntar", super::agente::MODO_CONVERSA, "");
            }
            *self.agente_de.borrow_mut() = Some(agente_chave);
        } else if !mostrar_agente {
            self.agente.raiz.set_visible(false);
        }
        let (acesso_ui, modo_ui) = if mostrar_agente {
            (Some(self.agente.acesso()), Some(self.agente.modo()))
        } else {
            (None, None)
        };

        let decisao = decisao(
            &marcadas,
            &item.id,
            modelo.as_ref().map(|m| m.id.as_str()),
            escolhido.as_deref(),
            tem_menu,
            impedimento.as_deref(),
            le,
            item.agente.as_ref(),
            chat_marcado,
            acesso_ui.as_deref(),
            modo_ui.as_deref(),
        );
        self.rodape.usar.set_label(&decisao.rotulo);
        self.rodape.usar.set_sensitive(decisao.sensivel);
        self.rodape.dica.set_text(&decisao.dica);
        // O balão tem o que não coube na linha; sem ele, repete a própria dica (para quem a vê cortada).
        let balao = if decisao.explicacao.is_empty() {
            decisao.dica.clone()
        } else {
            format!("{}\n{}", decisao.dica, decisao.explicacao)
        };
        self.rodape
            .dica
            .set_tooltip_text(if balao.is_empty() { None } else { Some(&balao) });
        self.rodape.dica.set_visible(!decisao.dica.is_empty());
    }

    /// O menu de esforço do modelo selecionado. Só é refeito quando muda o que ele descreve (outro
    /// provedor, modelo ou tarefa): senão cada atualização da janela apagaria a escolha da pessoa.
    fn montar_esforco(
        &self,
        de_quem: Option<(String, String, &'static str)>,
        modelo: Option<&Modelo>,
        uso: Uso<'_>,
        item: Option<&ItemProvedor>,
    ) {
        if *self.esforco_de.borrow() == de_quem {
            return;
        }
        match modelo {
            Some(m) => {
                let nivel = nivel_inicial(&m.esforcos, uso, self.lembrado.borrow().as_deref());
                let tarefa = de_quem.as_ref().map(|(_, _, t)| *t);
                let mapa = item.map(|i| &i.esforco_padrao);
                let assinatura = item.is_some_and(|i| i.assinatura_esforco());
                self.esforco.definir(
                    &m.esforcos,
                    m.esforco_padrao.as_deref(),
                    nivel.as_deref(),
                    if assinatura { tarefa } else { None },
                    if assinatura { mapa } else { None },
                );
            }
            None => self.esforco.definir(&[], None, None, None, None),
        }
        *self.esforco_de.borrow_mut() = de_quem;
    }

    /// A pessoa trocou o nível no menu: guarda a escolha (o próximo modelo abre nela) e refaz o botão e
    /// o rodapé.
    fn esforco_mudou(self: &Rc<Self>) {
        *self.lembrado.borrow_mut() = self.esforco.escolhido();
        self.atualizar_painel();
    }

    // ---- Usar

    fn usar(self: &Rc<Self>) {
        if !self.rodape.usar.is_sensitive() {
            return;
        }
        let (Some(item), Some(modelo)) = (self.provedor_atual(), self.lista.selecionado()) else {
            return;
        };
        let marcadas = self.tarefas_marcadas();
        if marcadas.is_empty() {
            return;
        }
        let nivel = self.esforco.escolhido();
        let tem_menu = !modelo.esforcos.is_empty();
        let chat_marcado = self.chat_marcado();
        let gravar_agente = chat_marcado && item.agente.is_some();
        let (acesso, modo, completo) = if gravar_agente {
            (
                self.agente.acesso(),
                self.agente.modo(),
                self.agente.agente_completo(),
            )
        } else {
            (String::new(), String::new(), false)
        };
        if !item.rapido && marcadas.iter().any(|t| t.0 == "corretor") {
            dialogos::informar(
                &self.win,
                &t!("dash.seletor.corretor_lento_titulo"),
                &t!("dash.seletor.corretor_lento_corpo"),
            );
            return;
        }

        let gravar: Rc<dyn Fn()> = Rc::new({
            let win = self.win.clone();
            let ao_terminar = self.entrada.ao_terminar.clone();
            let (item, modelo) = (item.clone(), modelo.clone());
            move || {
                let le: &aplicar::LeConf = &|chave| conf::get(chave);
                let mut pares = aplicar::pares_gravacao(
                    &marcadas,
                    &item.id,
                    &modelo.id,
                    nivel.as_deref(),
                    le,
                    tem_menu,
                    item.rapido,
                );
                if gravar_agente {
                    if let Some(ag) = &item.agente {
                        if aplicar::agente_mudaria(ag, &acesso, &modo, le) {
                            pares.push((CHAVE_ACESSO.to_string(), acesso.clone()));
                            pares.push((CHAVE_MODO.to_string(), modo.clone()));
                        }
                        if aplicar::agente_completo_mudaria(completo, le) {
                            pares.push((
                                CHAVE_AGENTE_COMPLETO.to_string(),
                                if completo { "true" } else { "false" }.into(),
                            ));
                        }
                    }
                }
                let refs: Vec<(&str, &str)> = pares
                    .iter()
                    .map(|(k, v)| (k.as_str(), v.as_str()))
                    .collect();
                if !ajustes::tentar_salvar_conf_varios(&refs) {
                    eprintln!("seletor: não gravei modelo escolhido");
                    return;
                }
                restart_ai();
                win.close();
                ao_terminar(true);
            }
        });
        if item.nuvem && !conf::get_bool("nuvem", false) {
            consentir_nuvem(Some(self.win.upcast_ref()), gravar, Rc::new(|| {}));
        } else {
            gravar();
        }
    }
}
