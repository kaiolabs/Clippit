//! A lista de modelos: nome e id, contexto e preços em colunas, e o cabeçalho delas.
//!
//! É uma `ListView`, que só cria as linhas que aparecem: o OpenRouter tem mais de quatrocentos modelos e
//! todos entram, sem cortar a lista.

use super::modelo::{contexto_curto, precos_curtos, Colunas, Modelo};
use gtk::prelude::*;
use gtk::{gio, glib};
use rust_i18n::t;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// Largura das colunas de números (contexto, entrada, saída). O cabeçalho usa a mesma, e é isso que
/// as mantém alinhadas com as linhas.
const LARGURA_NUMERO: i32 = 84;

/// Os rótulos de uma linha, para o `bind` atualizar sem navegar pela árvore de widgets.
#[derive(Clone)]
struct Celula {
    raiz: gtk::Box,
    nome: gtk::Label,
    em_uso: gtk::Label,
    id: gtk::Label,
    contexto: gtk::Label,
    entrada: gtk::Label,
    saida: gtk::Label,
}

impl Celula {
    fn nova() -> Celula {
        let raiz = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        raiz.set_margin_start(12);
        raiz.set_margin_end(12);
        raiz.set_margin_top(8);
        raiz.set_margin_bottom(8);

        let nome = gtk::Label::new(None);
        nome.add_css_class("clip-nome");
        nome.set_xalign(0.0);
        nome.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let em_uso = gtk::Label::new(Some(&t!("dash.seletor.em_uso")));
        em_uso.add_css_class("clip-pill");
        em_uso.add_css_class("accent");
        em_uso.set_valign(gtk::Align::Center);
        let linha_nome = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        linha_nome.append(&nome);
        linha_nome.append(&em_uso);

        let id = gtk::Label::new(None);
        id.add_css_class("clip-mono");
        id.set_xalign(0.0);
        id.set_ellipsize(gtk::pango::EllipsizeMode::Middle);

        let texto = gtk::Box::new(gtk::Orientation::Vertical, 2);
        texto.set_hexpand(true);
        texto.set_valign(gtk::Align::Center);
        texto.append(&linha_nome);
        texto.append(&id);
        raiz.append(&texto);

        let numero = || {
            let n = gtk::Label::new(None);
            n.add_css_class("clip-num");
            n.set_xalign(1.0);
            n.set_width_request(LARGURA_NUMERO);
            n.set_valign(gtk::Align::Center);
            raiz.append(&n);
            n
        };
        let (contexto, entrada, saida) = (numero(), numero(), numero());
        Celula {
            raiz,
            nome,
            em_uso,
            id,
            contexto,
            entrada,
            saida,
        }
    }

    fn mostrar(&self, m: &Modelo, colunas: Colunas, selo: Option<&str>) {
        self.nome.set_text(&m.nome);
        // Quando o provedor só conhece o id, o nome é o próprio id: não repete na linha de baixo.
        self.id.set_text(&m.id);
        self.id.set_visible(m.nome != m.id);
        if let Some(texto) = selo.filter(|t| !t.is_empty()) {
            self.em_uso.set_text(texto);
            self.em_uso.set_visible(true);
        } else {
            self.em_uso.set_visible(false);
        }

        self.contexto.set_visible(colunas.contexto);
        self.contexto
            .set_text(&m.contexto.map_or("—".to_string(), contexto_curto));
        let (entrada, saida) = precos_curtos(m);
        for (rotulo, texto) in [(&self.entrada, entrada), (&self.saida, saida)] {
            rotulo.set_visible(colunas.preco);
            rotulo.set_text(&texto);
            if m.gratis {
                rotulo.add_css_class("gratis");
            } else {
                rotulo.remove_css_class("gratis");
            }
        }
    }
}

/// O que as linhas consultam ao se ligar a um modelo.
struct Comum {
    colunas: Cell<Colunas>,
    /// Selo "Em uso: …" por id de modelo neste provedor.
    em_uso: RefCell<HashMap<String, String>>,
    celulas: RefCell<HashMap<usize, Celula>>,
}

/// Os títulos das colunas que dependem do provedor.
struct Titulos {
    contexto: gtk::Label,
    entrada: gtk::Label,
    saida: gtk::Label,
}

pub struct Lista {
    /// Títulos das colunas e a lista com rolagem.
    pub raiz: gtk::Box,
    vista: gtk::ListView,
    selecao: gtk::SingleSelection,
    loja: gio::ListStore,
    titulos: Titulos,
    comum: Rc<Comum>,
    /// Muda a cada vez que a lista é trocada ou que alguém pede para ela rolar até um modelo: uma
    /// rolagem que esperava o primeiro quadro e já ficou para trás é descartada.
    versao: Rc<Cell<u32>>,
}

impl Lista {
    pub fn nova() -> Lista {
        let comum = Rc::new(Comum {
            colunas: Cell::new(Colunas::default()),
            em_uso: RefCell::new(HashMap::new()),
            celulas: RefCell::new(HashMap::new()),
        });
        let loja = gio::ListStore::new::<glib::BoxedAnyObject>();
        let selecao = gtk::SingleSelection::new(Some(loja.clone()));
        selecao.set_autoselect(false);
        selecao.set_can_unselect(true);

        let vista = gtk::ListView::new(Some(selecao.clone()), Some(fabrica(comum.clone())));
        vista.add_css_class("clip-modelos");

        let rolagem = gtk::ScrolledWindow::new();
        rolagem.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
        rolagem.set_vexpand(true);
        rolagem.set_hexpand(true);
        rolagem.set_child(Some(&vista));

        let (cabecalho, titulos) = cabecalho();
        let raiz = gtk::Box::new(gtk::Orientation::Vertical, 0);
        raiz.append(&cabecalho);
        raiz.append(&rolagem);

        Lista {
            raiz,
            vista,
            selecao,
            loja,
            titulos,
            comum,
            versao: Rc::new(Cell::new(0)),
        }
    }

    /// Quais colunas existem para este provedor. Vale para as linhas que `preencher` criar a seguir.
    pub fn definir_colunas(&self, colunas: Colunas) {
        self.comum.colunas.set(colunas);
        self.titulos.contexto.set_visible(colunas.contexto);
        self.titulos.entrada.set_visible(colunas.preco);
        self.titulos.saida.set_visible(colunas.preco);
    }

    /// Mapa modelo → texto do selo. Vale para as linhas que `preencher` criar a seguir.
    pub fn definir_em_uso_mapa(&self, mapa: HashMap<String, String>) {
        *self.comum.em_uso.borrow_mut() = mapa;
    }

    /// Legado: um único modelo (selo simples).
    #[allow(dead_code)]
    pub fn definir_em_uso(&self, id: Option<String>) {
        let mut mapa = HashMap::new();
        if let Some(i) = id {
            mapa.insert(i, t!("dash.seletor.em_uso").into_owned());
        }
        self.definir_em_uso_mapa(mapa);
    }

    /// Troca a lista inteira. A seleção volta para `manter`, se ele ainda estiver na lista.
    pub fn preencher(&self, modelos: &[Modelo], manter: Option<&str>) {
        let itens: Vec<glib::BoxedAnyObject> = modelos
            .iter()
            .cloned()
            .map(glib::BoxedAnyObject::new)
            .collect();
        self.versao.set(self.versao.get().wrapping_add(1));
        self.loja.splice(0, self.loja.n_items(), &itens);
        let posicao = manter.and_then(|id| modelos.iter().position(|m| m.id == id));
        self.selecao
            .set_selected(posicao.map_or(gtk::INVALID_LIST_POSITION, |p| p as u32));
    }

    pub fn selecionado(&self) -> Option<Modelo> {
        self.selecao
            .selected_item()
            .and_downcast::<glib::BoxedAnyObject>()
            .map(|o| o.borrow::<Modelo>().clone())
    }

    /// Seleciona o modelo e leva a lista até ele. `false` se ele não está na lista.
    pub fn selecionar(&self, id: &str) -> bool {
        let achou = (0..self.loja.n_items()).find(|&i| {
            self.loja
                .item(i)
                .and_downcast::<glib::BoxedAnyObject>()
                .is_some_and(|o| o.borrow::<Modelo>().id == id)
        });
        let Some(posicao) = achou else {
            return false;
        };
        self.versao.set(self.versao.get().wrapping_add(1));
        self.selecao.set_selected(posicao);
        self.rolar_para(posicao);
        true
    }

    /// Leva a lista de volta ao primeiro modelo. Uma lista que acabou de ser trocada herda a rolagem da
    /// anterior: sem isto uma busca com poucos resultados abriria no meio deles, ou depois do último.
    /// Um `selecionar` logo em seguida prevalece.
    pub fn ir_ao_topo(&self) {
        self.rolar_para(0);
    }

    /// Rola até a linha. Rolar antes de a lista ser medida deixa buracos nela: espera o primeiro quadro.
    /// A ação existe no GTK 4.12 em diante; nas versões anteriores só o topo tem como voltar, e a lista
    /// fica onde está.
    fn rolar_para(&self, posicao: u32) {
        let versao = self.versao.get();
        let (vista, atual, loja) = (self.vista.clone(), self.versao.clone(), self.loja.clone());
        glib::timeout_add_local_once(std::time::Duration::from_millis(80), move || {
            if atual.get() != versao || posicao >= loja.n_items() {
                return;
            }
            let rolou = vista
                .activate_action("list.scroll-to-item", Some(&posicao.to_variant()))
                .is_ok();
            if !rolou && posicao == 0 {
                if let Some(rolagem) = vista.vadjustment() {
                    rolagem.set_value(0.0);
                }
            }
        });
    }

    /// Leva o foco do teclado para a lista (a seta para baixo da busca), selecionando o primeiro modelo
    /// se ainda não há nenhum.
    pub fn focar(&self) {
        if self.selecao.selected() == gtk::INVALID_LIST_POSITION && self.loja.n_items() > 0 {
            self.selecao.set_selected(0);
        }
        self.vista.grab_focus();
    }

    pub fn ao_selecionar(&self, f: impl Fn() + 'static) {
        self.selecao.connect_selected_notify(move |_| f());
    }

    /// Duplo clique ou Enter em um modelo.
    pub fn ao_ativar(&self, f: impl Fn() + 'static) {
        self.vista.connect_activate(move |_, _| f());
    }
}

fn fabrica(comum: Rc<Comum>) -> gtk::SignalListItemFactory {
    let fabrica = gtk::SignalListItemFactory::new();
    fabrica.connect_setup({
        let comum = comum.clone();
        move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let celula = Celula::nova();
            item.set_child(Some(&celula.raiz));
            comum
                .celulas
                .borrow_mut()
                .insert(celula.raiz.as_ptr() as usize, celula);
        }
    });
    fabrica.connect_bind({
        let comum = comum.clone();
        move |_, item| {
            let item = item.downcast_ref::<gtk::ListItem>().unwrap();
            let (Some(modelo), Some(raiz)) = (
                item.item().and_downcast::<glib::BoxedAnyObject>(),
                item.child().and_downcast::<gtk::Box>(),
            ) else {
                return;
            };
            let Some(celula) = comum
                .celulas
                .borrow()
                .get(&(raiz.as_ptr() as usize))
                .cloned()
            else {
                return;
            };
            let m = modelo.borrow::<Modelo>();
            let mapa = comum.em_uso.borrow();
            let selo = mapa.get(&m.id).map(String::as_str);
            celula.mostrar(&m, comum.colunas.get(), selo);
        }
    });
    fabrica.connect_teardown(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>().unwrap();
        if let Some(raiz) = item.child() {
            comum.celulas.borrow_mut().remove(&(raiz.as_ptr() as usize));
        }
    });
    fabrica
}

/// Os títulos das colunas, com as mesmas margens e larguras das linhas.
fn cabecalho() -> (gtk::Box, Titulos) {
    let barra = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    // 12 das linhas mais os 4 da margem de cada linha no CSS.
    barra.set_margin_start(16);
    barra.set_margin_end(16);
    barra.set_margin_top(4);
    barra.set_margin_bottom(6);

    let titulo = |texto: &str, dica: &str| {
        let t = gtk::Label::new(Some(texto));
        t.add_css_class("clip-col");
        t.set_tooltip_text((!dica.is_empty()).then_some(dica));
        t
    };
    let modelo = titulo(&t!("dash.seletor.coluna_modelo"), "");
    modelo.set_xalign(0.0);
    modelo.set_hexpand(true);
    barra.append(&modelo);

    let numero = |texto: &str, dica: &str| {
        let t = titulo(texto, dica);
        t.set_xalign(1.0);
        t.set_width_request(LARGURA_NUMERO);
        barra.append(&t);
        t
    };
    let titulos = Titulos {
        contexto: numero(
            &t!("dash.seletor.coluna_contexto"),
            &t!("dash.seletor.coluna_contexto_dica"),
        ),
        entrada: numero(
            &t!("dash.seletor.coluna_entrada"),
            &t!("dash.seletor.coluna_entrada_dica"),
        ),
        saida: numero(
            &t!("dash.seletor.coluna_saida"),
            &t!("dash.seletor.coluna_saida_dica"),
        ),
    };
    (barra, titulos)
}
