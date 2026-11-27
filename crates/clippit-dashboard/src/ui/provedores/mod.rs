//! Página "Provedores de IA": nuvem, chaves, OAuth e escolha de modelos remotos.
//!
//! - `pagina`: monta a página e refaz a lista de provedores
//! - `nuvem`: o grupo "Nuvem" (interruptor com consentimento, limite, reserva local, uso de hoje)
//! - `lista`: a linha expansível de cada provedor
//! - `chave`: guardar a chave de API
//! - `formulario`: cadastrar um provedor compatível com OpenAI
//! - `seletor`: a janela de escolha de modelos (também usada pela página Modelos)
//! - `dialogos` e `grupo`: peças compartilhadas

mod chave;
mod dialogos;
mod formulario;
mod grupo;
mod lista;
mod nuvem;
mod pagina;
mod seletor;

pub use pagina::create_page;
pub use seletor::escolher_modelo_nuvem;

use std::cell::RefCell;
use std::rc::Rc;

/// Refaz a lista de provedores (depois de salvar uma chave, remover um provedor, entrar por OAuth…).
type AtualizarLista = Rc<dyn Fn()>;
type SlotAtualizar = Rc<RefCell<Option<AtualizarLista>>>;

/// Quando o `clippit-correct` não responde (não instalado, travou, saiu com erro).
const SEM_RESPOSTA: &str =
    "Não consegui falar com o clippit-correct. Verifique se o Clippit está instalado.";
