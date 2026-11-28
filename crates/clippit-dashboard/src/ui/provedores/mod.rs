//! Página "Provedores de IA": nuvem, assinaturas, chaves de API, servidores locais e escolha de modelos.
//!
//! A página:
//! - `pagina`: monta a página e refaz a lista de provedores
//! - `nuvem`: o grupo "Nuvem" (interruptor com consentimento, limite, reserva local, uso de hoje)
//! - `grupo` e `lista`: os grupos de provedores e o cabeçalho de cada linha
//! - `assinatura`: Claude Code e Codex (instalar, entrar, escolher modelos)
//! - `api`, `chave`, `teste` e `oauth`: o corpo dos provedores de chave de API e dos locais
//! - `formulario`: cadastrar um provedor compatível com OpenAI
//! - `seletor`: a janela de escolha de modelos (também usada pela página Modelos)
//!
//! Peças compartilhadas:
//! - `widgets`: botões, selos e linhas no padrão do painel
//! - `dialogos`: consentimento da nuvem, confirmações e avisos
//! - `memoria`: o que sobrevive a uma atualização da lista
//! - `apresentacao` e `tarefa`: textos e estados, sem widgets (testáveis sem abrir janela)

mod api;
mod apresentacao;
mod assinatura;
mod chave;
mod conta;
mod dialogos;
mod formulario;
mod grupo;
mod lista;
mod memoria;
mod nuvem;
mod oauth;
mod pagina;
mod projetos;
pub mod seletor;
mod tarefa;
mod teste;
mod widgets;

pub use pagina::create_page;
pub use seletor::escolher_modelo_nuvem;

use memoria::Memoria;
use std::cell::RefCell;
use std::rc::Rc;

/// Refaz a lista de provedores (depois de salvar uma chave, remover um provedor, instalar um programa…).
type AtualizarLista = Rc<dyn Fn()>;
type SlotAtualizar = Rc<RefCell<Option<AtualizarLista>>>;

/// Quando o `clippit-correct` não responde (não instalado, travou, saiu com erro).
const SEM_RESPOSTA: &str =
    "Não consegui falar com o clippit-correct. Verifique se o Clippit está instalado.";

/// O que cada linha de provedor precisa para agir: refazer a lista, lembrar o que aconteceu e saber se o
/// sistema tem chaveiro.
#[derive(Clone)]
struct Contexto {
    atualizar: AtualizarLista,
    memoria: Rc<Memoria>,
    /// O chaveiro do sistema está disponível (senão a chave só pode ir para um arquivo, com consentimento).
    keyring: bool,
}
