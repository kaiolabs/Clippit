//! O painel em si: a barra lateral com as seções, a página aberta ao lado e a navegação entre elas.
//!
//! Padrão do GNOME (`AdwNavigationSplitView` + `AdwNavigationView`): escolher uma seção troca a página;
//! abrir uma subpágina empilha por cima, com o botão de voltar na barra de título.

use super::secoes::{secoes, subpaginas, Secao, SubPagina};
use crate::ui::kit::nav::{self, Destino, Navegador};
use adw::prelude::*;
use gtk::glib;
use libadwaita as adw;
use rust_i18n::t;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

/// Mesma largura das páginas montadas com o `kit::Pagina`, para as que ainda usam `AdwPreferencesPage`.
const LARGURA_LEGADA_SP: i32 = 800;
const LIMIAR_LEGADO_SP: i32 = 560;

pub struct Painel {
    sobreposicao: adw::ToastOverlay,
    pilha: adw::NavigationView,
    barra: gtk::ListBox,
    secoes: Vec<Secao>,
    subpaginas: Vec<SubPagina>,
    /// Páginas já montadas: voltar a uma tela não a refaz nem perde o que o usuário estava fazendo.
    cache: RefCell<HashMap<Destino, adw::NavigationPage>>,
    secao_atual: Cell<Option<Destino>>,
    /// Evita que escolher a linha da barra por código dispare a navegação de novo.
    mexendo_na_barra: Cell<bool>,
}

impl Painel {
    /// Monta o painel dentro da sobreposição, instala a navegação e abre `inicial`.
    pub fn montar(sobreposicao: &adw::ToastOverlay, inicial: Destino) -> Rc<Self> {
        let secoes = secoes();

        let barra = gtk::ListBox::new();
        barra.add_css_class("navigation-sidebar");
        barra.add_css_class("clip-sidebar");
        for secao in &secoes {
            barra.append(&linha_da_barra(secao));
        }

        let pilha = adw::NavigationView::new();

        let divisor = adw::NavigationSplitView::new();
        // Larga o bastante para "Inteligência artificial" (o nome mais longo, em negrito quando escolhido) caber
        // numa linha só: se quebrasse, a linha escolhida ficaria mais alta que as outras.
        divisor.set_min_sidebar_width(244.0);
        divisor.set_max_sidebar_width(300.0);
        divisor.set_sidebar_width_fraction(0.22);
        divisor.set_sidebar(Some(&pagina_da_barra_lateral(&barra)));
        divisor.set_content(Some(&adw::NavigationPage::new(
            &pilha,
            &t!("dashboard.title"),
        )));
        sobreposicao.set_child(Some(&divisor));

        let painel = Rc::new(Self {
            sobreposicao: sobreposicao.clone(),
            pilha,
            barra,
            secoes,
            subpaginas: subpaginas(),
            cache: RefCell::new(HashMap::new()),
            secao_atual: Cell::new(None),
            mexendo_na_barra: Cell::new(false),
        });

        let fraco = Rc::downgrade(&painel);
        painel.barra.connect_row_selected(move |_, linha| {
            let (Some(painel), Some(linha)) = (fraco.upgrade(), linha) else {
                return;
            };
            if painel.mexendo_na_barra.get() {
                return;
            }
            if let Some(secao) = painel.secoes.get(linha.index() as usize) {
                painel.mostrar_secao(secao.destino);
            }
        });

        nav::instalar(painel.clone());
        painel.ir_para(inicial);
        painel
    }

    fn escolher_na_barra(&self, destino: Destino) {
        let Some(posicao) = self.secoes.iter().position(|s| s.destino == destino) else {
            return;
        };
        self.mexendo_na_barra.set(true);
        self.barra
            .select_row(self.barra.row_at_index(posicao as i32).as_ref());
        self.mexendo_na_barra.set(false);
    }

    fn mostrar_secao(&self, destino: Destino) {
        let Some(secao) = self.secoes.iter().find(|s| s.destino == destino) else {
            return;
        };
        let raiz = self.pagina_em_cache(destino, &(secao.titulo)(), secao.raiz);
        if self.secao_atual.get() == Some(destino) {
            self.pilha.pop_to_page(&raiz);
            return;
        }
        self.pilha.replace(&[raiz]);
        self.secao_atual.set(Some(destino));
    }

    fn pagina_em_cache(
        &self,
        destino: Destino,
        titulo: &str,
        construir: fn() -> gtk::Widget,
    ) -> adw::NavigationPage {
        if let Some(pagina) = self.cache.borrow().get(&destino) {
            return pagina.clone();
        }
        let pagina = envolver(titulo, &construir());
        self.cache.borrow_mut().insert(destino, pagina.clone());
        pagina
    }

    fn na_pilha(&self, pagina: &adw::NavigationPage) -> bool {
        let pilha = self.pilha.navigation_stack();
        (0..pilha.n_items()).any(|i| {
            pilha
                .item(i)
                .and_then(|o| o.downcast::<adw::NavigationPage>().ok())
                .as_ref()
                == Some(pagina)
        })
    }
}

impl Navegador for Painel {
    fn ir_para(&self, destino: Destino) {
        if self.secoes.iter().any(|s| s.destino == destino) {
            self.escolher_na_barra(destino);
            self.mostrar_secao(destino);
            return;
        }
        let Some(sub) = self.subpaginas.iter().find(|s| s.destino == destino) else {
            return;
        };
        self.escolher_na_barra(sub.secao);
        self.mostrar_secao(sub.secao);
        let pagina = self.pagina_em_cache(destino, &(sub.titulo)(), sub.construir);
        if self.na_pilha(&pagina) {
            self.pilha.pop_to_page(&pagina);
        } else {
            self.pilha.push(&pagina);
        }
    }

    fn empurrar(&self, titulo: &str, pagina: gtk::Widget) {
        self.pilha.push(&envolver(titulo, &pagina));
    }

    fn voltar(&self) {
        self.pilha.pop();
    }

    fn recarregar(&self) {
        let sobreposicao = self.sobreposicao.clone();
        let inicial = self.secao_atual.get().unwrap_or(Destino::Geral);
        // Depois que quem pediu terminar: a tela de onde veio o pedido é uma das que vão ser trocadas.
        glib::idle_add_local_once(move || {
            Painel::montar(&sobreposicao, inicial);
        });
    }
}

fn linha_da_barra(secao: &Secao) -> adw::ActionRow {
    let linha = adw::ActionRow::new();
    linha.set_title(&(secao.titulo)());
    linha.add_prefix(&gtk::Image::from_icon_name(secao.icone));
    linha
}

fn pagina_da_barra_lateral(barra: &gtk::ListBox) -> adw::NavigationPage {
    let rolagem = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(barra)
        .build();
    let vista = adw::ToolbarView::new();
    vista.add_top_bar(&adw::HeaderBar::new());
    vista.set_content(Some(&rolagem));
    adw::NavigationPage::new(&vista, &t!("dashboard.title"))
}

/// Põe uma página dentro de uma `AdwNavigationPage` com a sua própria barra de título (que ganha o botão de
/// voltar sozinha quando a página está empilhada).
fn envolver(titulo: &str, conteudo: &gtk::Widget) -> adw::NavigationPage {
    largura_legada(conteudo);
    let vista = adw::ToolbarView::new();
    vista.add_top_bar(&adw::HeaderBar::new());
    vista.set_content(Some(conteudo));
    adw::NavigationPage::new(&vista, titulo)
}

/// As páginas que ainda são `AdwPreferencesPage` ficam com a mesma largura das demais. O `AdwClamp` interno
/// delas não é exposto pela biblioteca, então é preciso achá-lo.
fn largura_legada(pagina: &gtk::Widget) {
    fn procurar(w: &gtk::Widget) -> Option<adw::Clamp> {
        if let Some(c) = w.downcast_ref::<adw::Clamp>() {
            return Some(c.clone());
        }
        let mut filho = w.first_child();
        while let Some(f) = filho {
            if let Some(c) = procurar(&f) {
                return Some(c);
            }
            filho = f.next_sibling();
        }
        None
    }
    if !pagina.is::<adw::PreferencesPage>() {
        return;
    }
    if let Some(clamp) = procurar(pagina) {
        clamp.set_maximum_size(LARGURA_LEGADA_SP);
        clamp.set_tightening_threshold(LIMIAR_LEGADO_SP);
    }
}
