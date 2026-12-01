//! O que o seletor sabe de cada modelo e como a lista é filtrada, ordenada e escrita.
//!
//! Sem widgets: tudo aqui é testável sem abrir janela. A lista inteira vem de uma vez do
//! `clippit-correct --provedor-modelos` e é filtrada na própria janela (instantâneo, sem chamar o
//! backend a cada tecla).

use rust_i18n::t;
use serde_json::Value;
use std::cmp::Ordering;

/// Minúsculas sem acentos, para comparar buscas com nomes em português.
pub fn dobrar(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .map(|c| match c {
            'á' | 'à' | 'â' | 'ã' | 'ä' => 'a',
            'é' | 'è' | 'ê' | 'ë' => 'e',
            'í' | 'ì' | 'î' | 'ï' => 'i',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' => 'o',
            'ú' | 'ù' | 'û' | 'ü' => 'u',
            'ç' => 'c',
            'ñ' => 'n',
            _ => c,
        })
        .collect()
}

/// Um modelo da lista. Os campos que o provedor não informa ficam `None` (a maioria só lista os ids).
#[derive(Clone, Debug, PartialEq)]
pub struct Modelo {
    pub id: String,
    pub nome: String,
    pub contexto: Option<u64>,
    pub gratis: bool,
    pub tools: Option<bool>,
    pub visao: Option<bool>,
    /// US$ por 1 milhão de tokens.
    pub entrada: Option<f64>,
    pub saida: Option<f64>,
    /// Uma frase do próprio provedor sobre o modelo (vazia quando ele não diz nada).
    pub descricao: String,
    /// Os níveis de esforço de raciocínio que o modelo aceita, do menor para o maior: é o programa
    /// (Claude Code, Codex) quem diz. Vazio = o modelo não tem essa escolha.
    pub esforcos: Vec<String>,
    /// O nível que o modelo usa sozinho, quando o programa diz qual é.
    pub esforco_padrao: Option<String>,
    /// Posição na resposta do backend: alfabética nas listas longas, a do catálogo nas curtas.
    pub posicao: usize,
    /// `id` e `nome` em minúsculas, prontos para a busca e para a ordem por nome.
    busca: String,
    nome_minusculo: String,
}

impl Modelo {
    pub fn do_json(v: &Value, posicao: usize) -> Option<Modelo> {
        let id = v["id"].as_str().filter(|s| !s.is_empty())?;
        let nome = v["nome"].as_str().filter(|s| !s.is_empty()).unwrap_or(id);
        Some(Modelo {
            id: id.to_string(),
            nome: nome.to_string(),
            contexto: v["contexto"].as_u64().filter(|c| *c > 0),
            gratis: v["gratis"].as_bool() == Some(true),
            tools: v["tools"].as_bool(),
            visao: v["visao"].as_bool(),
            entrada: preco(&v["preco"]["entrada"]),
            saida: preco(&v["preco"]["saida"]),
            descricao: v["descricao"].as_str().unwrap_or("").trim().to_string(),
            esforcos: v["esforcos"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .filter(|n| !n.is_empty())
                .map(str::to_string)
                .collect(),
            esforco_padrao: v["esforco_padrao"]
                .as_str()
                .filter(|n| !n.is_empty())
                .map(str::to_string),
            posicao,
            busca: dobrar(&format!("{id} {nome}")),
            nome_minusculo: dobrar(nome),
        })
    }

    fn tem_preco(&self) -> bool {
        self.entrada.is_some() || self.saida.is_some()
    }

    /// Entrada mais saída: o jeito simples de dizer qual modelo é mais barato.
    fn preco_total(&self) -> Option<f64> {
        if self.gratis {
            return Some(0.0);
        }
        match (self.entrada, self.saida) {
            (None, None) => None,
            (e, s) => Some(e.unwrap_or(0.0) + s.unwrap_or(0.0)),
        }
    }
}

/// Um preço em US$ por milhão de tokens. Negativo não é preço: é como alguns provedores dizem "depende"
/// (os roteadores do OpenRouter), e uma lista guardada por uma versão antiga do backend ainda traz isso.
fn preco(v: &Value) -> Option<f64> {
    v.as_f64().filter(|p| *p >= 0.0)
}

/// Os modelos de uma resposta de `--provedor-modelos`, na ordem em que o backend mandou.
pub fn lista_do_json(v: &Value) -> Vec<Modelo> {
    v["modelos"]
        .as_array()
        .into_iter()
        .flatten()
        .enumerate()
        .filter_map(|(i, m)| Modelo::do_json(m, i))
        .collect()
}

/// O que a lista deste provedor tem para mostrar. Provedor que só lista ids (OpenAI, Ollama, as
/// assinaturas) fica sem colunas de preço e contexto e sem filtros que não filtrariam nada.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Colunas {
    pub contexto: bool,
    pub preco: bool,
    pub gratis: bool,
    pub tools: bool,
    pub visao: bool,
}

impl Colunas {
    pub fn de(modelos: &[Modelo]) -> Self {
        Colunas {
            contexto: modelos.iter().any(|m| m.contexto.is_some()),
            preco: modelos.iter().any(|m| m.tem_preco() || m.gratis),
            gratis: modelos.iter().any(|m| m.gratis),
            tools: modelos.iter().any(|m| m.tools.is_some()),
            visao: modelos.iter().any(|m| m.visao.is_some()),
        }
    }

    /// Alguma coisa além do nome: sem isso o painel de detalhes explica que o provedor não informa mais.
    pub fn alguma(&self) -> bool {
        *self != Colunas::default()
    }
}

/// A busca e os três filtros da barra de cima.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filtros {
    palavras: Vec<String>,
    pub gratis: bool,
    pub tools: bool,
    pub visao: bool,
}

impl Filtros {
    pub fn novo(busca: &str, gratis: bool, tools: bool, visao: bool) -> Self {
        Filtros {
            palavras: busca.split_whitespace().map(dobrar).collect(),
            gratis,
            tools,
            visao,
        }
    }

    /// Nada filtrando: a lista aparece inteira.
    pub fn vazio(&self) -> bool {
        self.palavras.is_empty() && !self.gratis && !self.tools && !self.visao
    }

    /// Todas as palavras da busca precisam aparecer no id ou no nome; "com ferramentas" e "com visão" só
    /// deixam passar quem o provedor garante que tem.
    pub fn aceita(&self, m: &Modelo) -> bool {
        if self.gratis && !m.gratis {
            return false;
        }
        if self.tools && m.tools != Some(true) {
            return false;
        }
        if self.visao && m.visao != Some(true) {
            return false;
        }
        self.palavras.iter().all(|p| m.busca.contains(p.as_str()))
    }
}

/// Como a lista é ordenada.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ordem {
    DaLista,
    Nome,
    MenorPreco,
    MaiorContexto,
}

impl Ordem {
    /// As ordens que dizem alguma coisa nesta lista: ordenar por preço ou contexto só faz sentido
    /// quando o provedor informa um deles.
    pub fn disponiveis(colunas: Colunas) -> Vec<Ordem> {
        let mut ordens = vec![Ordem::DaLista, Ordem::Nome];
        if colunas.preco {
            ordens.push(Ordem::MenorPreco);
        }
        if colunas.contexto {
            ordens.push(Ordem::MaiorContexto);
        }
        ordens
    }

    pub fn rotulo(self) -> String {
        match self {
            Ordem::DaLista => t!("dash.seletor.ordem_lista").into_owned(),
            Ordem::Nome => t!("dash.seletor.ordem_nome").into_owned(),
            Ordem::MenorPreco => t!("dash.seletor.ordem_preco").into_owned(),
            Ordem::MaiorContexto => t!("dash.seletor.ordem_contexto").into_owned(),
        }
    }

    /// Quem não tem a informação (preço, contexto) vai para o fim; o empate se resolve pelo nome.
    pub fn comparar(self, a: &Modelo, b: &Modelo) -> Ordering {
        let principal = match self {
            Ordem::DaLista => return a.posicao.cmp(&b.posicao),
            Ordem::Nome => Ordering::Equal,
            Ordem::MenorPreco => {
                sem_dado_por_ultimo(a.preco_total(), b.preco_total(), |x, y| x.total_cmp(&y))
            }
            Ordem::MaiorContexto => sem_dado_por_ultimo(a.contexto, b.contexto, |x, y| y.cmp(&x)),
        };
        principal
            .then_with(|| a.nome_minusculo.cmp(&b.nome_minusculo))
            .then_with(|| a.posicao.cmp(&b.posicao))
    }
}

fn sem_dado_por_ultimo<T>(
    a: Option<T>,
    b: Option<T>,
    ordem: impl Fn(T, T) -> Ordering,
) -> Ordering {
    match (a, b) {
        (Some(x), Some(y)) => ordem(x, y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    }
}

/// O aviso acima da lista. Quando o provedor não está pronto, o que falta é o que importa (e a lista
/// que aparece é só a sugerida); fora isso, é o que o backend contou: a consulta falhou, ou a lista
/// é a última guardada. Vazio quando não há nada a dizer.
pub fn aviso_da_lista(impedimento: Option<&str>, resposta: &Value) -> String {
    if let Some(motivo) = impedimento {
        return match resposta["apenas_sugeridos"].as_bool() {
            Some(true) => format!("{motivo}{}", t!("dash.seletor.aviso_sugeridos_sufixo")),
            _ => motivo.to_string(),
        };
    }
    // `do_cache` com `erro` é a lista de uma consulta antiga, usada porque a nova falhou; `do_cache`
    // sozinho é uma lista de menos de uma hora e não precisa de aviso. `apenas_sugeridos` com `erro` é a
    // consulta que falhou sem nenhuma lista guardada: a pessoa vê só a curta, do catálogo.
    match resposta["erro"].as_str().filter(|e| !e.is_empty()) {
        Some(erro) if resposta["do_cache"].as_bool() == Some(true) => {
            eprintln!("seletor: erro ao listar modelos (cache): {erro}");
            t!("dash.seletor.erro_lista_cache").into_owned()
        }
        Some(erro) if resposta["apenas_sugeridos"].as_bool() == Some(true) => {
            eprintln!("seletor: erro ao listar modelos (sugeridos): {erro}");
            t!("dash.seletor.erro_lista_so_sugeridos").into_owned()
        }
        Some(erro) => {
            eprintln!("seletor: erro ao listar modelos: {erro}");
            t!("dash.seletor.erro_lista_generico").into_owned()
        }
        None => String::new(),
    }
}

/// O contador acima da lista.
pub fn resumo(visiveis: u32, total: u32) -> String {
    match (visiveis, total) {
        (_, 0) => t!("dash.seletor.resumo_nenhum").into_owned(),
        (v, t) if v == t => match t {
            1 => t!("dash.seletor.resumo_um").into_owned(),
            n => t!("dash.seletor.resumo_varios", n = n).into_owned(),
        },
        (v, t) => t!("dash.seletor.resumo_parcial", visiveis = v, total = t).into_owned(),
    }
}

/// Janela de contexto na coluna da lista: "262 mil", "1,5 M", "512".
pub fn contexto_curto(tokens: u64) -> String {
    if tokens >= 1_000_000 {
        let milhoes = format!("{:.1}", tokens as f64 / 1_000_000.0);
        let milhoes = milhoes.trim_end_matches(".0").replace('.', ",");
        t!("dash.seletor.contexto_curto_m", n = milhoes).into_owned()
    } else if tokens >= 1000 {
        let mil = (tokens + 500) / 1000;
        t!("dash.seletor.contexto_curto_mil", n = mil).into_owned()
    } else {
        tokens.to_string()
    }
}

/// Janela de contexto por extenso, no painel de detalhes: "262.144 tokens".
pub fn contexto_extenso(tokens: u64) -> String {
    let digitos: Vec<char> = tokens.to_string().chars().collect();
    // De três em três, a partir do fim.
    let grupos: Vec<String> = digitos
        .rchunks(3)
        .rev()
        .map(|grupo| grupo.iter().collect())
        .collect();
    t!("dash.seletor.contexto_extenso", n = grupos.join(".")).into_owned()
}

/// Dólares por milhão de tokens como a pessoa lê: "3", "0,60", "0,0375".
pub fn dolares(v: f64) -> String {
    if v <= 0.0 {
        return "0".to_string();
    }
    if v < 0.0001 {
        return "<0,0001".to_string();
    }
    if (v - v.round()).abs() < 1e-9 {
        return format!("{}", v.round() as u64);
    }
    if v < 0.1 {
        let curto = format!("{v:.4}");
        return curto
            .trim_end_matches('0')
            .trim_end_matches('.')
            .replace('.', ",");
    }
    format!("{v:.2}").replace('.', ",")
}

/// As colunas "Entrada" e "Saída" de um modelo: "US$ 3", "Grátis" ou "—" quando o provedor não informa.
pub fn precos_curtos(m: &Modelo) -> (String, String) {
    if m.gratis {
        let gratis = t!("dash.seletor.gratis").into_owned();
        return (gratis.clone(), gratis);
    }
    let um = |p: Option<f64>| {
        p.map_or(t!("dash.seletor.preco_traco").into_owned(), |v| {
            t!("dash.seletor.preco_prefixo", valor = dolares(v)).into_owned()
        })
    };
    (um(m.entrada), um(m.saida))
}

/// A linha de preço do painel de detalhes: "US$ 0,15 / 1 M tokens".
pub fn preco_extenso(preco: Option<f64>, gratis: bool) -> String {
    match preco {
        _ if gratis => t!("dash.seletor.gratis").into_owned(),
        Some(v) => t!("dash.seletor.preco_extenso", valor = dolares(v)).into_owned(),
        None => t!("dash.seletor.nao_informado").into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const MODELOS: &str = include_str!("../../../../tests/fixtures/provedor_modelos.json");
    // As listas do Claude Code e do Codex: com descrição e níveis de esforço, sem contexto nem preço.
    const MODELOS_CLAUDE: &str =
        include_str!("../../../../tests/fixtures/provedor_modelos_cli.json");
    const MODELOS_CODEX: &str =
        include_str!("../../../../tests/fixtures/provedor_modelos_codex.json");

    fn modelo(v: Value) -> Modelo {
        Modelo::do_json(&v, 0).expect("modelo de teste com id")
    }

    fn do_backend() -> Vec<Modelo> {
        lista_do_json(&serde_json::from_str(MODELOS).unwrap())
    }

    #[test]
    fn lista_como_o_backend_manda() {
        let lista = do_backend();
        assert_eq!(lista.len(), 3);
        let gpt = &lista[0];
        assert_eq!(gpt.id, "openai/gpt-4o-mini");
        assert_eq!(gpt.nome, "GPT-4o mini");
        assert_eq!(gpt.contexto, Some(128_000));
        assert!(!gpt.gratis);
        assert_eq!((gpt.tools, gpt.visao), (Some(true), Some(true)));
        assert_eq!((gpt.entrada, gpt.saida), (Some(0.15), Some(0.6)));
        let llama = &lista[1];
        assert!(llama.gratis);
        assert_eq!(llama.visao, Some(false));
        // Só o id: o provedor não informa mais nada (tudo vem null) e o nome é o próprio id.
        let so_id = &lista[2];
        assert_eq!(so_id.nome, "gpt-4o-mini-2024-07-18");
        assert_eq!(so_id.contexto, None);
        assert_eq!((so_id.tools, so_id.visao), (None, None));
        assert_eq!((so_id.entrada, so_id.saida), (None, None));
        assert_eq!(
            lista.iter().map(|m| m.posicao).collect::<Vec<_>>(),
            [0, 1, 2]
        );
    }

    #[test]
    fn versao_e_esforco_como_o_programa_manda() {
        let claude = lista_do_json(&serde_json::from_str(MODELOS_CLAUDE).unwrap());
        assert_eq!(claude.len(), 4);
        assert_eq!(claude[0].nome, "Padrão da assinatura");
        assert_eq!(
            claude[0].descricao,
            "Opus 5.5 · Best for everyday, complex tasks"
        );
        let opus = &claude[1];
        assert_eq!(opus.nome, "Opus 5.5 (mais recente)");
        assert_eq!(opus.esforcos, ["low", "medium", "high", "xhigh", "max"]);
        assert_eq!(opus.esforco_padrao, None);
        // Opus 4.6 não tem `xhigh`; Haiku 4.5 não tem esforço nenhum.
        assert_eq!(claude[2].esforcos, ["low", "medium", "high", "max"]);
        assert!(claude[3].esforcos.is_empty());

        let codex = lista_do_json(&serde_json::from_str(MODELOS_CODEX).unwrap());
        assert_eq!(codex[1].id, "gpt-6-luna");
        assert_eq!(codex[1].esforco_padrao.as_deref(), Some("medium"));
        assert_eq!(codex[2].esforcos.last().map(String::as_str), Some("ultra"));
    }

    #[test]
    fn programa_que_so_diz_nome_e_esforco_nao_tem_colunas() {
        // Sem contexto, preço, ferramentas ou visão: o painel mostra a descrição e o esforço no lugar.
        for fixture in [MODELOS_CLAUDE, MODELOS_CODEX] {
            let lista = lista_do_json(&serde_json::from_str(fixture).unwrap());
            assert_eq!(Colunas::de(&lista), Colunas::default());
        }
    }

    #[test]
    fn lista_de_backend_antigo_nao_tem_esforco() {
        // Uma lista guardada antes de existir esforço não traz os campos novos: nada quebra.
        let m = modelo(json!({"id": "a"}));
        assert!(m.descricao.is_empty());
        assert!(m.esforcos.is_empty());
        assert_eq!(m.esforco_padrao, None);
    }

    #[test]
    fn esforco_com_lixo_no_json_e_ignorado() {
        let m = modelo(json!({
            "id": "a",
            "descricao": "  Rápido  ",
            "esforcos": ["low", "", 5, null, "high"],
            "esforco_padrao": ""
        }));
        assert_eq!(m.esforcos, ["low", "high"]);
        assert_eq!(m.esforco_padrao, None);
        assert_eq!(m.descricao, "Rápido");
    }

    #[test]
    fn preco_negativo_e_preco_que_depende() {
        // Roteador do OpenRouter: a API manda -1 e o backend antigo multiplicava por um milhão.
        let roteador = modelo(
            json!({"id": "openrouter/auto", "preco": {"entrada": -1000000.0, "saida": -1000000.0}}),
        );
        assert_eq!((roteador.entrada, roteador.saida), (None, None));
        assert_eq!(precos_curtos(&roteador), ("—".to_string(), "—".to_string()));
        assert_eq!(roteador.preco_total(), None);
        // Quem tem preço (inclusive zero) continua com ele.
        let pago = modelo(json!({"id": "a", "preco": {"entrada": 0.15, "saida": 0.0}}));
        assert_eq!((pago.entrada, pago.saida), (Some(0.15), Some(0.0)));
    }

    #[test]
    fn modelo_sem_id_nao_entra_na_lista() {
        let v = json!({"modelos": [{"nome": "Sem id"}, {"id": ""}, {"id": "ok"}]});
        let lista = lista_do_json(&v);
        assert_eq!(lista.len(), 1);
        assert_eq!(lista[0].id, "ok");
        assert!(lista_do_json(&Value::Null).is_empty());
    }

    #[test]
    fn colunas_so_aparecem_com_dados() {
        let completo = Colunas::de(&do_backend());
        assert_eq!(
            completo,
            Colunas {
                contexto: true,
                preco: true,
                gratis: true,
                tools: true,
                visao: true
            }
        );
        assert!(completo.alguma());
        // Provedor que só lista ids: nada para mostrar além do nome.
        let so_ids = vec![modelo(json!({"id": "a"})), modelo(json!({"id": "b"}))];
        assert_eq!(Colunas::de(&so_ids), Colunas::default());
        assert!(!Colunas::de(&so_ids).alguma());
        assert_eq!(Colunas::de(&[]), Colunas::default());
        // Cada coluna aparece sozinha quando só ela tem dado.
        let so_visao = vec![modelo(json!({"id": "a", "visao": false}))];
        let c = Colunas::de(&so_visao);
        assert_eq!(
            (c.visao, c.tools, c.contexto, c.preco, c.gratis),
            (true, false, false, false, false)
        );
    }

    #[test]
    fn aviso_acima_da_lista() {
        crate::ui::testes_i18n::com_idioma("pt", aviso_acima_da_lista_corpo);
    }

    fn aviso_acima_da_lista_corpo() {
        let sem_chave = json!({"apenas_sugeridos": true, "erro": "detalhe interno"});
        assert_eq!(
            aviso_da_lista(Some("OpenAI: Sem chave."), &sem_chave),
            "OpenAI: Sem chave. Abaixo, só os modelos sugeridos."
        );
        let publica = json!({"apenas_sugeridos": false, "erro": null});
        assert_eq!(
            aviso_da_lista(Some("OpenRouter: Sem chave."), &publica),
            "OpenRouter: Sem chave."
        );
        assert_eq!(aviso_da_lista(None, &publica), "");
        assert_eq!(
            aviso_da_lista(None, &json!({"erro": "", "do_cache": true})),
            ""
        );
        assert_eq!(
            aviso_da_lista(
                None,
                &json!({"modelos": [], "do_cache": true, "erro": null})
            ),
            ""
        );
        assert_eq!(
            aviso_da_lista(None, &json!({"erro": "erro bruto", "do_cache": false})),
            "Não consegui buscar a lista de modelos. Verifique sua conexão e tente de novo."
        );
        assert_eq!(
            aviso_da_lista(None, &json!({"erro": "erro bruto", "do_cache": true})),
            "Não consegui atualizar a lista. Mostrando a última que ficou guardada no computador."
        );
        assert_eq!(
            aviso_da_lista(
                None,
                &json!({
                    "erro": "erro bruto",
                    "apenas_sugeridos": true,
                    "do_cache": false
                })
            ),
            "Não consegui buscar a lista completa. Abaixo, só os modelos sugeridos."
        );
        assert_eq!(aviso_da_lista(None, &Value::Null), "");
    }

    #[test]
    fn busca_sem_acento_no_nome() {
        let m = modelo(json!({"id": "x", "nome": "Ação rápida"}));
        assert!(Filtros::novo("acao", false, false, false).aceita(&m));
        let meta = modelo(json!({"id": "y", "nome": "Méta avançada"}));
        assert!(Filtros::novo("meta", false, false, false).aceita(&meta));
        assert_eq!(dobrar("Méta Ção"), "meta cao");
    }

    #[test]
    fn busca_pede_todas_as_palavras_no_id_ou_no_nome() {
        let lista = do_backend();
        let acha = |busca: &str| -> Vec<&str> {
            let f = Filtros::novo(busca, false, false, false);
            lista
                .iter()
                .filter(|m| f.aceita(m))
                .map(|m| m.id.as_str())
                .collect()
        };
        assert_eq!(acha("").len(), 3);
        assert_eq!(acha("   ").len(), 3);
        assert_eq!(acha("LLAMA"), ["meta-llama/llama-3.3-70b-instruct:free"]);
        // Palavras em qualquer ordem, uma no nome e outra no id.
        assert_eq!(acha("mini openai"), ["openai/gpt-4o-mini"]);
        assert_eq!(acha("gpt 2024"), ["gpt-4o-mini-2024-07-18"]);
        assert!(acha("llama gpt").is_empty());
    }

    #[test]
    fn filtros_deixam_passar_so_quem_o_provedor_garante() {
        let lista = do_backend();
        let ids = |f: Filtros| -> Vec<String> {
            lista
                .iter()
                .filter(|m| f.aceita(m))
                .map(|m| m.id.clone())
                .collect()
        };
        assert_eq!(
            ids(Filtros::novo("", true, false, false)),
            ["meta-llama/llama-3.3-70b-instruct:free"]
        );
        // `null` (não informado) não conta como "tem": só `true`.
        assert_eq!(
            ids(Filtros::novo("", false, true, false)),
            [
                "openai/gpt-4o-mini",
                "meta-llama/llama-3.3-70b-instruct:free"
            ]
        );
        assert_eq!(
            ids(Filtros::novo("", false, false, true)),
            ["openai/gpt-4o-mini"]
        );
        assert!(ids(Filtros::novo("", true, false, true)).is_empty());
        assert!(Filtros::novo("  ", false, false, false).vazio());
        assert!(!Filtros::novo("x", false, false, false).vazio());
        assert!(!Filtros::novo("", false, true, false).vazio());
    }

    #[test]
    fn ordens_da_lista() {
        let lista = do_backend();
        let ordenar = |ordem: Ordem| -> Vec<String> {
            let mut v = lista.clone();
            v.sort_by(|a, b| ordem.comparar(a, b));
            v.into_iter().map(|m| m.id).collect()
        };
        assert_eq!(
            ordenar(Ordem::DaLista),
            [
                "openai/gpt-4o-mini",
                "meta-llama/llama-3.3-70b-instruct:free",
                "gpt-4o-mini-2024-07-18"
            ]
        );
        // Por nome (sem diferença entre maiúsculas e minúsculas).
        assert_eq!(
            ordenar(Ordem::Nome),
            [
                "openai/gpt-4o-mini",
                "gpt-4o-mini-2024-07-18",
                "meta-llama/llama-3.3-70b-instruct:free"
            ]
        );
        // O grátis primeiro, depois o pago, e quem não informa preço por último.
        assert_eq!(
            ordenar(Ordem::MenorPreco),
            [
                "meta-llama/llama-3.3-70b-instruct:free",
                "openai/gpt-4o-mini",
                "gpt-4o-mini-2024-07-18"
            ]
        );
        // Contexto do maior para o menor; sem informação no fim.
        assert_eq!(
            ordenar(Ordem::MaiorContexto),
            [
                "meta-llama/llama-3.3-70b-instruct:free",
                "openai/gpt-4o-mini",
                "gpt-4o-mini-2024-07-18"
            ]
        );
    }

    #[test]
    fn so_oferece_a_ordem_que_o_provedor_permite() {
        crate::ui::testes_i18n::com_idioma("pt", so_oferece_a_ordem_que_o_provedor_permite_corpo);
    }

    fn so_oferece_a_ordem_que_o_provedor_permite_corpo() {
        let rotulos = |c: Colunas| -> Vec<String> {
            Ordem::disponiveis(c)
                .into_iter()
                .map(Ordem::rotulo)
                .collect()
        };
        assert_eq!(
            rotulos(Colunas::default()),
            ["Ordem da lista", "Nome (A–Z)"]
        );
        assert_eq!(
            rotulos(Colunas::de(&do_backend())),
            [
                "Ordem da lista",
                "Nome (A–Z)",
                "Menor preço",
                "Maior contexto"
            ]
        );
        let so_contexto = Colunas {
            contexto: true,
            ..Colunas::default()
        };
        assert_eq!(
            rotulos(so_contexto),
            ["Ordem da lista", "Nome (A–Z)", "Maior contexto"]
        );
    }

    #[test]
    fn empate_se_resolve_pelo_nome() {
        let a = Modelo::do_json(&json!({"id": "z", "nome": "Zeta", "contexto": 8000}), 0).unwrap();
        let b = Modelo::do_json(&json!({"id": "a", "nome": "Alfa", "contexto": 8000}), 1).unwrap();
        assert_eq!(Ordem::MaiorContexto.comparar(&a, &b), Ordering::Greater);
        assert_eq!(Ordem::MenorPreco.comparar(&a, &b), Ordering::Greater);
    }

    #[test]
    fn contador_da_lista() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            assert_eq!(resumo(0, 0), "Nenhum modelo");
            assert_eq!(resumo(1, 1), "1 modelo");
            assert_eq!(resumo(441, 441), "441 modelos");
            assert_eq!(resumo(37, 441), "37 de 441 modelos");
            assert_eq!(resumo(0, 441), "0 de 441 modelos");
        });
    }

    #[test]
    fn contexto_na_coluna_e_por_extenso() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            assert_eq!(contexto_curto(512), "512");
            assert_eq!(contexto_curto(8192), "8 mil");
            assert_eq!(contexto_curto(128_000), "128 mil");
            assert_eq!(contexto_curto(262_144), "262 mil");
            assert_eq!(contexto_curto(1_000_000), "1 M");
            assert_eq!(contexto_curto(1_048_576), "1 M");
            assert_eq!(contexto_curto(1_500_000), "1,5 M");
            assert_eq!(contexto_extenso(512), "512 tokens");
            assert_eq!(contexto_extenso(8192), "8.192 tokens");
            assert_eq!(contexto_extenso(262_144), "262.144 tokens");
            assert_eq!(contexto_extenso(1_048_576), "1.048.576 tokens");
        });
    }

    #[test]
    fn dolares_como_se_fala() {
        assert_eq!(dolares(0.0), "0");
        assert_eq!(dolares(3.0), "3");
        assert_eq!(dolares(75.0), "75");
        assert_eq!(dolares(0.6), "0,60");
        assert_eq!(dolares(0.15), "0,15");
        assert_eq!(dolares(2.5), "2,50");
        assert_eq!(dolares(12.5), "12,50");
        assert_eq!(dolares(0.05), "0,05");
        assert_eq!(dolares(0.0375), "0,0375");
        assert_eq!(dolares(0.00001), "<0,0001");
    }

    #[test]
    fn precos_na_coluna_e_por_extenso() {
        crate::ui::testes_i18n::com_idioma("pt", || {
            let lista = do_backend();
            assert_eq!(
                precos_curtos(&lista[0]),
                ("US$ 0,15".to_string(), "US$ 0,60".to_string())
            );
            assert_eq!(
                precos_curtos(&lista[1]),
                ("Grátis".to_string(), "Grátis".to_string())
            );
            assert_eq!(precos_curtos(&lista[2]), ("—".to_string(), "—".to_string()));
            assert_eq!(
                preco_extenso(lista[0].entrada, false),
                "US$ 0,15 / 1 M tokens"
            );
            assert_eq!(preco_extenso(Some(0.0), true), "Grátis");
            assert_eq!(preco_extenso(None, false), "Não informado");
        });
    }
}
