//! Os endereços do painel e o jeito de chegar neles a partir de qualquer página.
//!
//! A barra lateral só lista as seções; as subpáginas abrem por cima delas, com o botão de voltar. Quem quer
//! mandar o usuário para outro lugar ("ligue em Nuvem e assinaturas") usa `ir_para` em vez de só citar o nome.

use std::cell::RefCell;
use std::rc::Rc;

/// Toda tela do painel que outra tela pode abrir.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Destino {
    // Seções (a barra lateral)
    Geral,
    Atalhos,
    Privacidade,
    Escrita,
    Ia,
    Lancador,
    // Subpáginas
    AtalhosLancador,
    PrivacidadeRegras,
    PrivacidadeCofre,
    EscritaSelo,
    EscritaApps,
    EscritaDesempenho,
    EscritaQualidade,
    IaModelos,
    IaNuvem,
    IaAssistente,
    IaDocumentos,
    IaAgentes,
    LancadorGuia,
}

/// O que o painel sabe fazer de navegação; o `shell` implementa e instala.
pub(crate) trait Navegador {
    fn ir_para(&self, destino: Destino);
    /// Abre uma subpágina avulsa por cima da seção atual (para detalhes que não têm endereço próprio).
    fn empurrar(&self, titulo: &str, pagina: gtk::Widget);
    fn voltar(&self);
    /// Refaz a janela inteira, por exemplo depois de trocar o idioma.
    fn recarregar(&self);
}

thread_local! {
    static NAVEGADOR: RefCell<Option<Rc<dyn Navegador>>> = const { RefCell::new(None) };
}

pub(crate) fn instalar(navegador: Rc<dyn Navegador>) {
    NAVEGADOR.with(|n| *n.borrow_mut() = Some(navegador));
}

fn com_navegador(acao: impl FnOnce(&dyn Navegador)) {
    // Clona antes de chamar: a ação pode mexer na navegação e pedir o navegador de novo.
    let navegador = NAVEGADOR.with(|n| n.borrow().clone());
    if let Some(n) = navegador {
        acao(n.as_ref());
    }
}

pub fn ir_para(destino: Destino) {
    com_navegador(|n| n.ir_para(destino));
}

pub fn empurrar(titulo: &str, pagina: gtk::Widget) {
    com_navegador(|n| n.empurrar(titulo, pagina));
}

pub fn voltar() {
    com_navegador(|n| n.voltar());
}

pub fn recarregar() {
    com_navegador(|n| n.recarregar());
}
