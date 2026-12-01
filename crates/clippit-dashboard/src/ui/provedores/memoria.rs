//! O que a página lembra entre uma atualização da lista e a seguinte.
//!
//! A lista é refeita do zero a cada mudança (chave salva, programa instalado…). Sem isto, cada atualização
//! fecharia as linhas que a pessoa abriu, esqueceria um teste que acabou de rodar e deixaria o botão
//! "Instalar" ativo de novo no meio de uma instalação.

use super::apresentacao::Teste;
use super::tarefa::{Estado, Tarefa};
use std::any::Any;
use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::rc::Rc;

#[derive(Default)]
pub(super) struct Memoria {
    abertos: RefCell<HashSet<String>>,
    tarefas: RefCell<HashMap<String, Tarefa>>,
    testes: RefCell<HashMap<String, Teste>>,
    /// Como redesenhar a linha de cada provedor com o que está na memória (as linhas feitas na última
    /// atualização).
    desenhos: RefCell<HashMap<String, Rc<dyn Fn()>>>,
    /// As peças (widgets que mudam depois de montados) das linhas da última atualização. Os cliques e os
    /// desenhos só guardam referências fracas a elas: um botão que guardasse as peças, que guardam o botão,
    /// nunca sairia da memória. Quem as mantém vivas é esta lista, até a lista de provedores ser refeita.
    pecas: RefCell<Vec<Rc<dyn Any>>>,
}

impl Memoria {
    pub(super) fn nova() -> Rc<Self> {
        Rc::new(Self::default())
    }

    pub(super) fn aberto(&self, id: &str) -> bool {
        self.abertos.borrow().contains(id)
    }

    pub(super) fn lembrar_aberto(&self, id: &str, aberto: bool) {
        let mut abertos = self.abertos.borrow_mut();
        if aberto {
            abertos.insert(id.to_string());
        } else {
            abertos.remove(id);
        }
    }

    pub(super) fn tarefa(&self, id: &str) -> Option<Tarefa> {
        self.tarefas.borrow().get(id).cloned()
    }

    pub(super) fn definir_tarefa(&self, id: &str, tarefa: Tarefa) {
        self.tarefas.borrow_mut().insert(id.to_string(), tarefa);
    }

    /// Mexe na tarefa do provedor, se houver, e devolve o estado em que ela ficou.
    pub(super) fn mexer_na_tarefa(&self, id: &str, f: impl FnOnce(&mut Tarefa)) -> Option<Estado> {
        let mut tarefas = self.tarefas.borrow_mut();
        let tarefa = tarefas.get_mut(id)?;
        f(tarefa);
        Some(tarefa.estado)
    }

    /// As tarefas que deram certo já cumpriram o papel (a lista nova mostra o estado de verdade); as que
    /// falharam ficam, para a linha dizer por quê.
    pub(super) fn limpar_concluidas(&self) {
        self.tarefas
            .borrow_mut()
            .retain(|_, t| t.estado != Estado::Concluida);
    }

    pub(super) fn teste(&self, id: &str) -> Option<Teste> {
        self.testes.borrow().get(id).cloned()
    }

    pub(super) fn definir_teste(&self, id: &str, teste: Teste) {
        self.testes.borrow_mut().insert(id.to_string(), teste);
    }

    /// A chave mudou: o resultado do teste antigo não vale mais.
    pub(super) fn esquecer_teste(&self, id: &str) {
        self.testes.borrow_mut().remove(id);
    }

    pub(super) fn registrar_desenho(&self, id: &str, desenho: Rc<dyn Fn()>) {
        self.desenhos.borrow_mut().insert(id.to_string(), desenho);
    }

    /// Entrega as peças de uma linha para a memória mantê-las vivas até a próxima atualização da lista.
    pub(super) fn guardar_pecas(&self, pecas: Rc<dyn Any>) {
        self.pecas.borrow_mut().push(pecas);
    }

    /// A lista vai ser refeita: as peças e os desenhos das linhas antigas não servem mais.
    pub(super) fn nova_geracao(&self) {
        // Solta os empréstimos antes de destruir: o fim de uma peça pode mexer na memória.
        let pecas = self.pecas.take();
        let desenhos = self.desenhos.take();
        drop((pecas, desenhos));
    }

    /// Redesenha a linha do provedor (se ela ainda existe) com o que está na memória.
    pub(super) fn redesenhar(&self, id: &str) {
        // Solta o empréstimo antes de chamar: o desenho lê a memória.
        let desenho = self.desenhos.borrow().get(id).cloned();
        if let Some(desenho) = desenho {
            desenho();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::provedores::tarefa::Servico;
    use crate::ui::testes_i18n::com_idioma;
    use serde_json::json;
    use std::cell::Cell;

    #[test]
    fn linhas_abertas_sao_lembradas() {
        let m = Memoria::nova();
        assert!(!m.aberto("groq"));
        m.lembrar_aberto("groq", true);
        assert!(m.aberto("groq"));
        assert!(!m.aberto("openai"));
        m.lembrar_aberto("groq", false);
        assert!(!m.aberto("groq"));
    }

    #[test]
    fn tarefa_sobrevive_ate_acabar_e_so_a_que_falhou_fica() {
        let m = Memoria::nova();
        m.definir_tarefa("cli-codex", Tarefa::comecar(Servico::Instalar));
        m.definir_tarefa("cli-claude", Tarefa::comecar(Servico::Entrar));
        let depois = m.mexer_na_tarefa("cli-codex", |t| t.receber(&json!({"estado": "ok"})));
        assert_eq!(depois, Some(Estado::Concluida));
        let depois = m.mexer_na_tarefa("cli-claude", |t| {
            t.receber(&json!({"estado": "erro", "erro": "x"}))
        });
        assert_eq!(depois, Some(Estado::Falhou));
        assert_eq!(m.mexer_na_tarefa("outro", |_| {}), None);

        m.limpar_concluidas();
        assert!(
            m.tarefa("cli-codex").is_none(),
            "a concluída já cumpriu o papel"
        );
        assert_eq!(
            m.tarefa("cli-claude").map(|t| t.estado),
            Some(Estado::Falhou)
        );
    }

    #[test]
    fn teste_vale_ate_a_chave_mudar() {
        let m = Memoria::nova();
        assert!(m.teste("groq").is_none());
        m.definir_teste("groq", Teste::rodando());
        assert_eq!(m.teste("groq"), Some(Teste::rodando()));
        m.esquecer_teste("groq");
        assert!(m.teste("groq").is_none());
    }

    #[test]
    fn redesenho_chama_o_ultimo_desenho_registrado() {
        let m = Memoria::nova();
        let chamadas = Rc::new(Cell::new(0));
        m.redesenhar("groq"); // sem desenho: nada acontece
        for peso in [1, 10] {
            let c = chamadas.clone();
            m.registrar_desenho("groq", Rc::new(move || c.set(c.get() + peso)));
        }
        m.redesenhar("groq");
        // A atualização da lista troca o desenho: o antigo (de uma linha já destruída) não roda mais.
        assert_eq!(chamadas.get(), 10);
    }

    #[test]
    fn nova_geracao_solta_as_pecas_e_os_desenhos() {
        let m = Memoria::nova();
        let peca = Rc::new(0u8);
        let fraca = Rc::downgrade(&peca);
        m.guardar_pecas(peca);
        assert!(fraca.upgrade().is_some(), "a memória mantém a peça viva");

        let chamadas = Rc::new(Cell::new(0));
        let c = chamadas.clone();
        m.registrar_desenho("groq", Rc::new(move || c.set(c.get() + 1)));
        m.nova_geracao();

        assert!(
            fraca.upgrade().is_none(),
            "a lista nova solta a peça antiga"
        );
        m.redesenhar("groq");
        assert_eq!(chamadas.get(), 0, "o desenho antigo não roda mais");
    }

    #[test]
    fn desenho_pode_ler_a_memoria() {
        // O texto do teste "rodando" é traduzido; o idioma é global, então a comparação roda com ele fixo.
        com_idioma("pt", || {
            let m = Memoria::nova();
            let lido = Rc::new(RefCell::new(None));
            let (fraca, l) = (Rc::downgrade(&m), lido.clone());
            m.registrar_desenho(
                "groq",
                Rc::new(move || {
                    if let Some(m) = fraca.upgrade() {
                        *l.borrow_mut() = m.teste("groq");
                    }
                }),
            );
            m.definir_teste("groq", Teste::rodando());
            m.redesenhar("groq");
            assert_eq!(*lido.borrow(), Some(Teste::rodando()));
        });
    }
}
