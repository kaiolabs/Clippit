//! O nível de esforço de raciocínio (baixo, médio, alto…) de um modelo: os nomes em português e o que o
//! menu do seletor oferece. Sem widgets: tudo aqui é testável sem abrir janela.
//!
//! Quem diz quais níveis existem, para cada modelo, é o próprio programa (Claude Code, Codex): o backend
//! passa a lista em `esforcos` e o painel só dá nome a ela. A escolha vai para o `esforco_<tarefa>` do
//! `corretor.conf`, ao lado do `modelo_<tarefa>`; vazio quer dizer "o programa decide".

/// A chave do `corretor.conf` com o nível de esforço de uma tarefa (`esforco_chat`).
pub fn chave(tarefa: &str) -> String {
    format!("esforco_{tarefa}")
}

/// O nome do nível como a pessoa lê: `xhigh` é "Extra alto". Um nível que o painel não conhece (o programa
/// pode ganhar um amanhã) aparece com o nome que ele deu, com a primeira letra maiúscula.
pub fn rotulo(nivel: &str) -> String {
    match nivel {
        "none" => "Nenhum".to_string(),
        "minimal" => "Mínimo".to_string(),
        "low" => "Baixo".to_string(),
        "medium" => "Médio".to_string(),
        "high" => "Alto".to_string(),
        "xhigh" => "Extra alto".to_string(),
        "max" => "Máximo".to_string(),
        outro => {
            let texto = outro.replace('_', " ");
            let mut letras = texto.chars();
            match letras.next() {
                Some(primeira) => primeira.to_uppercase().chain(letras).collect(),
                None => String::new(),
            }
        }
    }
}

/// O nome do nível nas pílulas do seletor, que precisam caber lado a lado: "Méd" no lugar de "Médio".
pub fn rotulo_pilula(nivel: &str) -> String {
    match nivel {
        "medium" => String::from("Méd"),
        "minimal" => String::from("Mín"),
        outro => rotulo(outro),
    }
}

/// O que o nível significa, numa frase. Vazio para um nível que o painel não conhece: melhor calar do
/// que inventar o que ele faz.
pub fn descricao(nivel: &str) -> &'static str {
    match nivel {
        "none" => "Sem raciocínio extra: responde direto.",
        "minimal" => "Quase sem raciocínio: o mais rápido.",
        "low" => "Respostas rápidas, com pouco raciocínio. Bom para tarefas simples.",
        "medium" => "Equilibra velocidade e qualidade.",
        "high" => {
            "Raciocina mais antes de responder: melhor em problemas difíceis, um pouco mais lento."
        }
        "xhigh" => "Raciocínio bem profundo. Mais lento e gasta mais da sua cota.",
        "max" => "O máximo de raciocínio. É o mais lento e o que mais gasta da sua cota.",
        _ => "",
    }
}

/// Os níveis que um modelo aceita, lidos da lista que o seletor de modelos deixou guardada
/// (`modelos-<provedor>.json`, na pasta de cache do Clippit). Vazio quando a lista ainda não foi guardada ou o
/// modelo não tem níveis: aí a página não oferece o atalho de esforço (só o seletor, que consulta o provedor).
pub fn niveis_em(arquivo: &std::path::Path, modelo: &str) -> Vec<String> {
    let Ok(texto) = std::fs::read_to_string(arquivo) else {
        return Vec::new();
    };
    let Ok(dados) = serde_json::from_str::<serde_json::Value>(&texto) else {
        return Vec::new();
    };
    let id = if modelo.is_empty() { "padrao" } else { modelo };
    dados["modelos"]
        .as_array()
        .and_then(|lista| lista.iter().find(|m| m["id"].as_str() == Some(id)))
        .and_then(|m| m["esforcos"].as_array())
        .map(|niveis| {
            niveis
                .iter()
                .filter_map(|n| n.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

/// `niveis_em` na pasta de cache do usuário.
pub fn niveis_guardados(provedor: &str, modelo: &str) -> Vec<String> {
    let Some(cache) = dirs::cache_dir() else {
        return Vec::new();
    };
    niveis_em(
        &cache
            .join("clippit")
            .join(format!("modelos-{provedor}.json")),
        modelo,
    )
}

/// Uma linha do menu de esforço.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opcao {
    /// `None` é "o padrão do programa": nada é enviado a ele.
    pub nivel: Option<String>,
    pub rotulo: String,
    pub descricao: String,
}

impl Opcao {
    /// O texto da pílula: o nível curto, ou "Auto" / "Padrão" para a linha em que o programa decide.
    pub fn pilula(&self) -> String {
        match &self.nivel {
            Some(n) => rotulo_pilula(n),
            None if self.rotulo.starts_with("Automático") => "Auto".to_string(),
            None => "Padrão".to_string(),
        }
    }
}

/// Rótulo da primeira linha do menu para provedores de assinatura (`esforco_padrao` no JSON).
pub fn rotulo_automatico(tarefa: &str, mapa: &std::collections::HashMap<String, String>) -> String {
    match mapa.get(tarefa).map(|s| s.trim()).filter(|s| !s.is_empty()) {
        Some(nivel) => format!("Automático ({})", rotulo(nivel)),
        None => "Automático".to_string(),
    }
}

/// As linhas do menu de um modelo: primeiro o padrão do programa, depois cada nível que o modelo aceita,
/// na ordem em que o programa os deu (do menor para o maior). Modelo sem níveis: nenhuma linha.
pub fn opcoes(esforcos: &[String], padrao_do_modelo: Option<&str>) -> Vec<Opcao> {
    if esforcos.is_empty() {
        return Vec::new();
    }
    let padrao = match padrao_do_modelo.filter(|p| !p.is_empty()) {
        Some(p) => Opcao {
            nivel: None,
            rotulo: format!("Padrão do modelo ({})", rotulo(p)),
            descricao: format!("O nível que o modelo usa sozinho: {}.", rotulo(p)),
        },
        None => Opcao {
            nivel: None,
            rotulo: "Padrão do programa".to_string(),
            descricao: "O programa decide o nível de esforço.".to_string(),
        },
    };
    let mut linhas = vec![padrao];
    linhas.extend(esforcos.iter().map(|n| Opcao {
        nivel: Some(n.clone()),
        rotulo: rotulo(n),
        descricao: descricao(n).to_string(),
    }));
    linhas
}

/// Igual a `opcoes`, mas a primeira linha usa `rotulo_automatico` quando há mapa de tarefa (Codex, Claude Code).
pub fn opcoes_assinatura(
    esforcos: &[String],
    _padrao_do_modelo: Option<&str>,
    tarefa: &str,
    esforco_padrao: &std::collections::HashMap<String, String>,
) -> Vec<Opcao> {
    if esforcos.is_empty() {
        return Vec::new();
    }
    let auto = Opcao {
        nivel: None,
        rotulo: rotulo_automatico(tarefa, esforco_padrao),
        descricao: "O programa decide o nível de esforço para esta tarefa.".to_string(),
    };
    let mut linhas = vec![auto];
    linhas.extend(esforcos.iter().map(|n| Opcao {
        nivel: Some(n.clone()),
        rotulo: rotulo(n),
        descricao: descricao(n).to_string(),
    }));
    linhas
}

/// Para quem é o menu quando um modelo é selecionado.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Uso<'a> {
    /// É o modelo que a tarefa usa hoje, com este esforço guardado (`None`: o padrão do programa).
    Este(Option<&'a str>),
    /// Outro modelo: o menu começa no que a pessoa escolheu por último, se ele o aceita.
    Outro,
}

/// O nível que o menu mostra ao selecionar um modelo. Para o modelo em uso é o que está guardado; para
/// outro, o último que a pessoa escolheu nesta janela, para ela comparar modelos sem refazer a escolha.
/// Um nível que o modelo não aceita nunca é mostrado: vira o padrão do programa.
pub fn nivel_inicial(esforcos: &[String], uso: Uso<'_>, lembrado: Option<&str>) -> Option<String> {
    let candidato = match uso {
        Uso::Este(guardado) => guardado,
        Uso::Outro => lembrado,
    };
    candidato
        .filter(|n| esforcos.iter().any(|e| e == n))
        .map(str::to_string)
}

/// O que o botão principal do seletor faz com o modelo selecionado e o nível do menu (legado).
#[cfg_attr(not(test), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Acao {
    /// A tarefa já usa este modelo (com este nível): não há o que gravar.
    JaEmUso,
    /// A tarefa já usa este modelo, mas a pessoa trocou o nível no menu.
    AplicarEsforco,
    /// Passar a tarefa para este modelo, com o nível do menu.
    Usar,
}

/// `tem_menu`: o modelo oferece níveis. `escolhido` é o que o menu mostra e `guardado` o que a tarefa
/// tem no `corretor.conf` (`None`: o padrão do programa).
#[cfg_attr(not(test), allow(dead_code))]
pub fn acao(em_uso: bool, tem_menu: bool, escolhido: Option<&str>, guardado: Option<&str>) -> Acao {
    match (em_uso, tem_menu && escolhido != guardado) {
        (false, _) => Acao::Usar,
        (true, true) => Acao::AplicarEsforco,
        (true, false) => Acao::JaEmUso,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn niveis(lista: &[&str]) -> Vec<String> {
        lista.iter().map(|n| n.to_string()).collect()
    }

    #[test]
    fn textos_das_pilulas() {
        assert_eq!(rotulo_pilula("medium"), "Méd");
        assert_eq!(rotulo_pilula("xhigh"), "Extra alto");
        assert_eq!(rotulo_pilula("ultra"), "Ultra");
        let linhas = opcoes(&niveis(&["low", "medium"]), None);
        let textos: Vec<String> = linhas.iter().map(Opcao::pilula).collect();
        assert_eq!(textos, ["Padrão", "Baixo", "Méd"]);
        let mapa = std::collections::HashMap::from([("chat".to_string(), "low".to_string())]);
        let auto = opcoes_assinatura(&niveis(&["low"]), None, "chat", &mapa);
        assert_eq!(auto[0].pilula(), "Auto");
    }

    #[test]
    fn chave_do_esforco_ao_lado_do_modelo() {
        assert_eq!(chave("chat"), "esforco_chat");
        assert_eq!(chave("acoes"), "esforco_acoes");
    }

    #[test]
    fn nomes_dos_niveis_em_portugues() {
        let esperado = [
            ("none", "Nenhum"),
            ("minimal", "Mínimo"),
            ("low", "Baixo"),
            ("medium", "Médio"),
            ("high", "Alto"),
            ("xhigh", "Extra alto"),
            ("max", "Máximo"),
        ];
        for (nivel, nome) in esperado {
            assert_eq!(rotulo(nivel), nome, "{nivel}");
        }
    }

    #[test]
    fn nivel_desconhecido_aparece_com_o_nome_do_programa() {
        assert_eq!(rotulo("ultra"), "Ultra");
        assert_eq!(rotulo("deep_think"), "Deep think");
        assert_eq!(rotulo(""), "");
    }

    #[test]
    fn so_descreve_o_que_conhece() {
        for nivel in ["none", "minimal", "low", "medium", "high", "xhigh", "max"] {
            assert!(!descricao(nivel).is_empty(), "{nivel}");
        }
        assert_eq!(descricao("ultra"), "");
        assert_eq!(descricao("deep_think"), "");
    }

    #[test]
    fn menu_comeca_no_padrao_e_segue_a_ordem_do_programa() {
        let linhas = opcoes(&niveis(&["low", "medium", "high", "xhigh", "max"]), None);
        let rotulos: Vec<&str> = linhas.iter().map(|o| o.rotulo.as_str()).collect();
        assert_eq!(
            rotulos,
            [
                "Padrão do programa",
                "Baixo",
                "Médio",
                "Alto",
                "Extra alto",
                "Máximo"
            ]
        );
        assert_eq!(linhas[0].nivel, None);
        assert_eq!(linhas[3].nivel.as_deref(), Some("high"));
        assert_eq!(linhas[0].descricao, "O programa decide o nível de esforço.");
    }

    #[test]
    fn padrao_do_modelo_diz_qual_e() {
        let linhas = opcoes(&niveis(&["low", "medium", "high"]), Some("medium"));
        assert_eq!(linhas[0].rotulo, "Padrão do modelo (Médio)");
        assert_eq!(
            linhas[0].descricao,
            "O nível que o modelo usa sozinho: Médio."
        );
        assert_eq!(linhas[0].nivel, None);
        // Padrão vazio é como não saber.
        assert_eq!(
            opcoes(&niveis(&["low"]), Some(""))[0].rotulo,
            "Padrão do programa"
        );
    }

    #[test]
    fn rotulo_automatico_usa_mapa_da_tarefa() {
        use std::collections::HashMap;
        let mut mapa = HashMap::new();
        mapa.insert("chat".into(), "low".into());
        assert_eq!(rotulo_automatico("chat", &mapa), "Automático (Baixo)");
        assert_eq!(rotulo_automatico("doutor", &mapa), "Automático");
    }

    #[test]
    fn modelo_sem_niveis_nao_tem_menu() {
        assert!(opcoes(&[], None).is_empty());
        assert!(opcoes(&[], Some("medium")).is_empty());
    }

    #[test]
    fn nivel_de_um_modelo_novo_entra_no_menu_sem_descricao() {
        let linhas = opcoes(&niveis(&["low", "ultra"]), None);
        assert_eq!(linhas[2].rotulo, "Ultra");
        assert_eq!(linhas[2].nivel.as_deref(), Some("ultra"));
        assert_eq!(linhas[2].descricao, "");
    }

    #[test]
    fn nivel_inicial_do_modelo_em_uso_e_o_guardado() {
        let n = niveis(&["low", "high", "max"]);
        assert_eq!(
            nivel_inicial(&n, Uso::Este(Some("high")), Some("max")),
            Some("high".to_string())
        );
        // Em uso sem esforço guardado: o padrão do programa, mesmo que a pessoa tenha escolhido outro antes.
        assert_eq!(nivel_inicial(&n, Uso::Este(None), Some("max")), None);
    }

    #[test]
    fn outro_modelo_comeca_no_ultimo_nivel_escolhido_se_ele_aceita() {
        let n = niveis(&["low", "high", "max"]);
        assert_eq!(
            nivel_inicial(&n, Uso::Outro, Some("high")),
            Some("high".to_string())
        );
        assert_eq!(nivel_inicial(&n, Uso::Outro, None), None);
        // Este modelo não tem `xhigh`: volta ao padrão em vez de mostrar um nível que não existe.
        assert_eq!(nivel_inicial(&n, Uso::Outro, Some("xhigh")), None);
    }

    #[test]
    fn nivel_guardado_que_o_modelo_nao_aceita_nao_e_mostrado() {
        let n = niveis(&["low", "high"]);
        assert_eq!(nivel_inicial(&n, Uso::Este(Some("max")), None), None);
        assert_eq!(
            nivel_inicial(&[], Uso::Este(Some("high")), Some("high")),
            None
        );
    }

    #[test]
    fn outro_modelo_sempre_e_para_usar() {
        assert_eq!(acao(false, true, Some("high"), Some("high")), Acao::Usar);
        assert_eq!(acao(false, false, None, None), Acao::Usar);
    }

    #[test]
    fn modelo_em_uso_com_o_mesmo_nivel_nao_tem_o_que_gravar() {
        assert_eq!(acao(true, true, Some("high"), Some("high")), Acao::JaEmUso);
        assert_eq!(acao(true, true, None, None), Acao::JaEmUso);
    }

    #[test]
    fn modelo_em_uso_com_outro_nivel_aplica_so_o_esforco() {
        assert_eq!(
            acao(true, true, Some("max"), Some("high")),
            Acao::AplicarEsforco
        );
        assert_eq!(acao(true, true, Some("low"), None), Acao::AplicarEsforco);
        assert_eq!(acao(true, true, None, Some("low")), Acao::AplicarEsforco);
    }

    #[test]
    fn modelo_sem_menu_nao_tem_esforco_para_aplicar() {
        // Mesmo com um nível sobrando no conf: sem menu, o botão só olha o modelo.
        assert_eq!(acao(true, false, None, Some("high")), Acao::JaEmUso);
    }

    #[test]
    fn niveis_do_cache_do_seletor() {
        let pasta = std::env::temp_dir().join(format!("clippit-niveis-{}", std::process::id()));
        std::fs::create_dir_all(&pasta).unwrap();
        let arquivo = pasta.join("modelos-cli-codex.json");
        std::fs::write(
            &arquivo,
            r#"{"formato": 2, "modelos": [
                {"id": "padrao", "esforcos": ["low", "high"]},
                {"id": "gpt-5.6-terra", "esforcos": ["low", "medium", "ultra"]},
                {"id": "sem-niveis", "esforcos": []}]}"#,
        )
        .unwrap();
        assert_eq!(
            niveis_em(&arquivo, "gpt-5.6-terra"),
            ["low", "medium", "ultra"]
        );
        assert_eq!(niveis_em(&arquivo, ""), ["low", "high"]);
        assert!(niveis_em(&arquivo, "sem-niveis").is_empty());
        assert!(niveis_em(&pasta.join("nao-existe.json"), "padrao").is_empty());
        std::fs::remove_dir_all(&pasta).unwrap();
    }
}
