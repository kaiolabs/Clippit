//! A janela "Escolher modelo": o provedor, a busca, a lista e o que fazer com o modelo escolhido.
//!
//! A lista inteira do provedor vem de uma vez do `clippit-correct --provedor-modelos` e é filtrada e
//! ordenada aqui mesmo: buscar, ligar um filtro ou trocar a ordem é instantâneo, sem chamar o backend.

use super::super::dialogos::consentir_nuvem;
use super::super::SEM_RESPOSTA;
use super::detalhes::{Cenario, Detalhes};
use super::esforco::Esforco;
use super::lista::Lista;
use super::modelo::{aviso_da_lista, lista_do_json, resumo, Colunas, Filtros, Modelo, Ordem};
use super::montagem::{barra, definir_ordens, estados, rodape, Barra, Estados, Rodape};
use super::provedor::{indice_inicial, itens, ItemProvedor};
use super::tarefas::{self, Tarefa};
use crate::ui::backend::{restart_ai, run_async};
use crate::ui::conf;
use crate::ui::esforco::{acao, chave as chave_do_esforco, nivel_inicial, Acao, Uso};
use crate::ui::ia_ref::{argv_provedor_modelos, parse_json_resposta, referencia_nuvem, TAREFAS};
use adw::prelude::*;
use gtk::glib;
use gtk::prelude::*;
use libadwaita as adw;
use serde_json::Value;
use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};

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
    tarefas: Vec<Tarefa>,
    /// As ordens do menu "Ordenar", na mesma ordem dele.
    ordens: Vec<Ordem>,
}

impl Dados {
    fn novo() -> Dados {
        Dados {
            provedores: Vec::new(),
            modelos: Vec::new(),
            colunas: Colunas::default(),
            tarefas: Vec::new(),
            ordens: Ordem::disponiveis(Colunas::default()),
        }
    }
}

struct Janela {
    win: adw::Window,
    barra: Barra,
    aviso: gtk::Label,
    pilha: gtk::Stack,
    estados: Estados,
    lista: Lista,
    /// A coluna da direita: os detalhes do modelo e, embaixo, o nível de esforço dele.
    coluna: gtk::Box,
    detalhes: Detalhes,
    esforco: Esforco,
    rodape: Rodape,
    dados: RefCell<Dados>,
    /// O último modelo que ficou selecionado nesta lista. Uma busca ou um filtro pode escondê-lo (e a
    /// seleção some junto): ele volta selecionado assim que a lista voltar a mostrá-lo.
    escolhido: RefCell<Option<String>>,
    /// Para quem é o menu de esforço agora: (provedor, modelo, tarefa). Ele só é refeito quando isso
    /// muda; senão cada atualização da janela apagaria a escolha da pessoa.
    esforco_de: RefCell<Option<(String, String, &'static str)>>,
    /// O último nível que a pessoa escolheu neste provedor. O próximo modelo abre nele (se o aceitar):
    /// dá para comparar modelos sem refazer a escolha a cada um.
    lembrado: RefCell<Option<String>>,
    /// Ligado enquanto o código mexe nos menus e nos filtros: os avisos de "mudou" não valem.
    montando: Cell<bool>,
    /// Cada carga ganha um número: a resposta de uma carga antiga não pode entrar na lista da nova.
    geracao: Cell<u32>,
    entrada: Entrada,
}

pub fn abrir(entrada: Entrada) {
    let janela = Janela::nova(entrada);
    janela.ligar();
    // A janela é a dona dela mesma até fechar: os botões só guardam referências fracas.
    let dona = RefCell::new(Some(janela.clone()));
    janela.win.connect_close_request(move |_| {
        dona.borrow_mut().take();
        glib::Propagation::Proceed
    });
    janela.win.present();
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

/// A chave tem algum valor no `corretor.conf`?
fn tem_valor(chave: &str) -> bool {
    conf::get(chave).is_some_and(|v| !v.trim().is_empty())
}

impl Janela {
    fn nova(entrada: Entrada) -> Rc<Janela> {
        let win = adw::Window::new();
        win.set_title(Some("Escolher modelo"));
        win.set_default_size(980, 740);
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
        aviso.set_margin_start(16);
        aviso.set_margin_end(16);
        aviso.set_margin_bottom(10);
        aviso.set_visible(false);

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
        // Os detalhes ocupam a altura toda (e rolam se não couberem); o esforço, só para o modelo que
        // tem essa escolha, fica embaixo deles.
        let coluna = gtk::Box::new(gtk::Orientation::Vertical, 12);
        coluna.set_hexpand(false);
        detalhes.raiz.set_vexpand(true);
        coluna.append(&detalhes.raiz);
        coluna.append(&esforco.raiz);
        let centro = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        centro.set_margin_start(16);
        centro.set_margin_end(16);
        centro.set_margin_bottom(12);
        centro.set_vexpand(true);
        centro.append(&cartao);
        centro.append(&coluna);

        let rodape = rodape();

        let raiz = gtk::Box::new(gtk::Orientation::Vertical, 0);
        raiz.append(&adw::HeaderBar::new());
        raiz.append(&barra.raiz);
        raiz.append(&aviso);
        raiz.append(&centro);
        raiz.append(&rodape.raiz);
        win.set_content(Some(&raiz));

        Rc::new(Janela {
            win,
            barra,
            aviso,
            pilha,
            estados,
            lista,
            coluna,
            detalhes,
            esforco,
            rodape,
            dados: RefCell::new(Dados::novo()),
            escolhido: RefCell::new(None),
            esforco_de: RefCell::new(None),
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
        self.rodape
            .tarefa
            .connect_selected_notify(chamar(&fraco, Janela::tarefa_mudou));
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
    }

    // ---- O que está selecionado

    fn provedor_atual(&self) -> Option<ItemProvedor> {
        let posicao = self.barra.provedor.selected() as usize;
        self.dados.borrow().provedores.get(posicao).cloned()
    }

    fn tarefa_atual(&self) -> Option<Tarefa> {
        let posicao = self.rodape.tarefa.selected() as usize;
        self.dados.borrow().tarefas.get(posicao).copied()
    }

    fn ordem_atual(&self) -> Ordem {
        let posicao = self.barra.ordem.selected() as usize;
        let dados = self.dados.borrow();
        dados.ordens.get(posicao).copied().unwrap_or(Ordem::DaLista)
    }

    /// O que a tarefa escolhida usa hoje, como `provedor:modelo`; vazio se é um modelo local.
    fn valor_da_tarefa(&self) -> String {
        self.tarefa_atual()
            .and_then(|t| conf::get(t.2))
            .unwrap_or_default()
    }

    /// O modelo que a tarefa escolhida usa hoje, se for deste provedor.
    fn modelo_em_uso(&self) -> Option<String> {
        let item = self.provedor_atual()?;
        tarefas::em_uso(&self.valor_da_tarefa())
            .filter(|(provedor, _)| *provedor == item.id)
            .map(|(_, modelo)| modelo)
    }

    /// O nível de esforço que a tarefa escolhida tem guardado; `None` é o padrão do programa.
    fn esforco_guardado(&self) -> Option<String> {
        let tarefa = self.tarefa_atual()?;
        conf::get(&chave_do_esforco(tarefa.0))
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
    }

    fn chip_ligado(chip: &gtk::ToggleButton) -> bool {
        chip.is_visible() && chip.is_active()
    }

    // ---- Carregar

    fn carregar_provedores(self: &Rc<Self>) {
        self.mostrar_carregando("Carregando provedores…");
        let fraco = Rc::downgrade(self);
        run_async(&["--provedores"], move |saida| {
            if let Some(j) = fraco.upgrade() {
                j.receber_provedores(parse_json_resposta(&saida));
            }
        });
    }

    fn receber_provedores(self: &Rc<Self>, resposta: Value) {
        let todos = itens(&resposta);
        if todos.is_empty() {
            let texto = if resposta.is_null() {
                SEM_RESPOSTA
            } else {
                "Nenhum provedor está configurado."
            };
            self.mostrar_mensagem("Não consegui listar os provedores", texto, true, false);
            return;
        }
        // O provedor de onde a pessoa veio; senão o do modelo que a tarefa usa hoje.
        let da_tarefa = self
            .entrada
            .tarefa
            .as_deref()
            .and_then(|id| TAREFAS.iter().find(|t| t.0 == id))
            .and_then(|t| conf::get(t.2))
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
        self.refazer_tarefas();
        self.carregar_modelos(false);
    }

    /// As tarefas que o provedor atende: as assinaturas são lentas demais para o Corretor.
    fn refazer_tarefas(&self) {
        let Some(item) = self.provedor_atual() else {
            return;
        };
        let disponiveis = tarefas::disponiveis(true, item.rapido);
        let anterior = self
            .tarefa_atual()
            .map(|t| t.0.to_string())
            .or_else(|| self.entrada.tarefa.clone());
        let escolhida = tarefas::inicial(&disponiveis, anterior.as_deref());
        let nomes: Vec<&str> = disponiveis.iter().map(|t| t.1).collect();
        self.dados.borrow_mut().tarefas = disponiveis;
        self.montando.set(true);
        self.rodape
            .tarefa
            .set_model(Some(&gtk::StringList::new(&nomes)));
        self.rodape.tarefa.set_selected(escolhida as u32);
        self.montando.set(false);
    }

    fn carregar_modelos(self: &Rc<Self>, atualizar: bool) {
        let Some(item) = self.provedor_atual() else {
            return;
        };
        self.geracao.set(self.geracao.get().wrapping_add(1));
        let minha = self.geracao.get();
        self.barra.atualizar.set_sensitive(false);
        self.aviso.set_visible(false);
        // Os filtros voltam quando a lista chegar e se souber quais ela comporta.
        for chip in [&self.barra.gratis, &self.barra.tools, &self.barra.visao] {
            chip.set_visible(false);
        }
        self.dados.borrow_mut().modelos.clear();
        self.escolhido.borrow_mut().take();
        self.lista.preencher(&[], None);
        self.mostrar_carregando("Carregando modelos…");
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
            self.mostrar_mensagem("Não consegui listar os modelos", SEM_RESPOSTA, true, false);
            return;
        }
        let modelos = lista_do_json(&resposta);
        let aviso = aviso_da_lista(item.impedimento().as_deref(), &resposta);
        if modelos.is_empty() {
            let texto = if aviso.is_empty() {
                "Este provedor não informou nenhum modelo."
            } else {
                aviso.as_str()
            };
            self.mostrar_mensagem("Nenhum modelo para escolher", texto, true, false);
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
        self.aviso.set_visible(!aviso.is_empty());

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
        if let Some(id) = self.modelo_em_uso() {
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

    fn tarefa_mudou(self: &Rc<Self>) {
        if self.montando.get() {
            return;
        }
        // Muda o modelo "em uso" (o selo da lista) e o que o rodapé diz. Os modelos são os mesmos: a
        // lista fica onde estava.
        self.refiltrar(false);
        self.atualizar_painel();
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
        self.lista.definir_em_uso(self.modelo_em_uso());
        self.lista.preencher(&visiveis, mantido.as_deref());
        if voltar_ao_topo {
            self.lista.ir_ao_topo();
        }
        if let Some(id) = de_volta {
            self.lista.selecionar(&id);
        }

        let mut contador = resumo(visiveis.len() as u32, total as u32);
        if colunas.preco {
            contador.push_str(" · preços em US$ por milhão de tokens");
        }
        self.barra.contador.set_text(&contador);

        if visiveis.is_empty() {
            self.mostrar_mensagem(
                "Nenhum modelo com esses filtros",
                "Tente outras palavras ou tire algum filtro.",
                false,
                !filtros.vazio(),
            );
        } else {
            self.mostrar_lista();
        }
        self.atualizar_painel();
    }

    // ---- O que a janela mostra

    fn mostrar_lista(&self) {
        self.pilha.set_visible_child_name("lista");
        self.coluna.set_visible(true);
    }

    fn mostrar_carregando(&self, texto: &str) {
        self.estados.texto_carregando.set_text(texto);
        self.pilha.set_visible_child_name("carregando");
        self.coluna.set_visible(false);
    }

    fn mostrar_mensagem(&self, titulo: &str, texto: &str, tentar: bool, limpar: bool) {
        self.estados.titulo.set_text(titulo);
        self.estados.texto.set_text(texto);
        self.estados.tentar.set_visible(tentar);
        self.estados.limpar.set_visible(limpar);
        self.pilha.set_visible_child_name("mensagem");
        self.coluna.set_visible(false);
    }

    /// Os detalhes do modelo selecionado, o nível de esforço dele, o que a tarefa usa hoje e se dá para
    /// usar este.
    fn atualizar_painel(self: &Rc<Self>) {
        let (Some(item), Some(tarefa)) = (self.provedor_atual(), self.tarefa_atual()) else {
            self.rodape.usar.set_sensitive(false);
            self.montar_esforco(None, None, Uso::Outro);
            return;
        };
        let modelo = self.lista.selecionado();
        if let Some(m) = &modelo {
            *self.escolhido.borrow_mut() = Some(m.id.clone());
        }
        let em_uso = modelo
            .as_ref()
            .is_some_and(|m| self.modelo_em_uso().is_some_and(|id| id == m.id));
        let cenario = modelo.as_ref().map(|m| Cenario {
            colunas: self.dados.borrow().colunas,
            em_uso,
            avisos: tarefas::avisos(tarefa.0, item.nuvem, m),
        });
        self.detalhes.mostrar(modelo.as_ref(), cenario.as_ref());

        let guardado = self.esforco_guardado();
        let de_quem = modelo
            .as_ref()
            .map(|m| (item.id.clone(), m.id.clone(), tarefa.0));
        let uso = if em_uso {
            Uso::Este(guardado.as_deref())
        } else {
            Uso::Outro
        };
        self.montar_esforco(de_quem, modelo.as_ref(), uso);

        let hoje = tarefas::descrever_atual(&self.valor_da_tarefa(), guardado.as_deref());
        self.rodape.atual.set_text(&format!("Hoje: {hoje}"));
        self.rodape.atual.set_tooltip_text(Some(&hoje));

        // Modelo em uso e só o nível mudou: o botão aplica o nível. Modelo em uso e nada mudou: não há o
        // que gravar.
        let tem_menu = modelo.as_ref().is_some_and(|m| !m.esforcos.is_empty());
        let escolhido = self.esforco.escolhido();
        let que_fazer = acao(em_uso, tem_menu, escolhido.as_deref(), guardado.as_deref());
        let impedimento = item.impedimento();
        self.rodape.usar.set_label(match que_fazer {
            Acao::AplicarEsforco => "Aplicar esforço",
            Acao::JaEmUso | Acao::Usar => "Usar este modelo",
        });
        self.rodape
            .usar
            .set_sensitive(modelo.is_some() && impedimento.is_none() && que_fazer != Acao::JaEmUso);
        let dica = match (&impedimento, que_fazer) {
            (Some(motivo), _) => Some(motivo.as_str()),
            (None, Acao::JaEmUso) if tem_menu => {
                Some("Esta tarefa já usa este modelo, com este nível de esforço.")
            }
            (None, Acao::JaEmUso) => Some("Esta tarefa já usa este modelo."),
            (None, Acao::AplicarEsforco) => {
                Some("Guarda o nível de esforço escolhido para esta tarefa.")
            }
            (None, Acao::Usar) => None,
        };
        self.rodape.usar.set_tooltip_text(dica);
    }

    /// O menu de esforço do modelo selecionado. Só é refeito quando muda o que ele descreve (outro
    /// provedor, modelo ou tarefa): senão cada atualização da janela apagaria a escolha da pessoa.
    fn montar_esforco(
        &self,
        de_quem: Option<(String, String, &'static str)>,
        modelo: Option<&Modelo>,
        uso: Uso<'_>,
    ) {
        if *self.esforco_de.borrow() == de_quem {
            return;
        }
        match modelo {
            Some(m) => {
                let nivel = nivel_inicial(&m.esforcos, uso, self.lembrado.borrow().as_deref());
                self.esforco
                    .definir(&m.esforcos, m.esforco_padrao.as_deref(), nivel.as_deref());
            }
            None => self.esforco.definir(&[], None, None),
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
        let (Some(item), Some(tarefa), Some(modelo)) = (
            self.provedor_atual(),
            self.tarefa_atual(),
            self.lista.selecionado(),
        ) else {
            return;
        };
        let (chave, valor) = (tarefa.2, referencia_nuvem(&item.id, &modelo.id));
        // O nível vai junto com o modelo: o `esforco_<tarefa>` é do modelo que está ao lado dele.
        let chave_esforco = chave_do_esforco(tarefa.0);
        let nivel = self.esforco.escolhido();
        let gravar: Rc<dyn Fn()> = Rc::new({
            let win = self.win.clone();
            let ao_terminar = self.entrada.ao_terminar.clone();
            move || {
                conf::set(chave, &valor);
                match &nivel {
                    Some(n) => conf::set(&chave_esforco, n),
                    // Sem nível (o padrão do programa, ou um modelo que não tem a escolha): só apaga o de
                    // antes, que era de outro modelo. Quem nunca usou esforço não ganha uma linha vazia.
                    None if tem_valor(&chave_esforco) => conf::set(&chave_esforco, ""),
                    None => {}
                }
                restart_ai();
                win.close();
                ao_terminar(true);
            }
        });
        // Mandar o que você digita para a internet só com o seu OK: o consentimento vem agora, quando
        // a pessoa decide usar um modelo de nuvem (e não quando ela só abre a lista para olhar).
        if item.nuvem && !conf::get_bool("nuvem", false) {
            consentir_nuvem(Some(self.win.upcast_ref()), gravar, Rc::new(|| {}));
        } else {
            gravar();
        }
    }
}
