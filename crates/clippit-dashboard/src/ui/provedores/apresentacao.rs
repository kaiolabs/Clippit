//! O que a página diz de cada provedor: selos do cabeçalho, grupos e textos das linhas.
//!
//! Só funções puras sobre o JSON do `clippit-correct --provedores` e do `--provedor-testar`: dá para
//! testar sem abrir janela. O andamento da instalação e do login fica em `tarefa`.

use serde_json::Value;

/// Cor do selo: verde (pronto), cinza (só informa) ou âmbar (falta alguma coisa).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tom {
    Ok,
    Neutro,
    Aviso,
}

/// O texto de um campo do JSON, se existir e não for vazio.
pub fn texto<'a>(v: &'a Value, campo: &str) -> Option<&'a str> {
    v[campo].as_str().filter(|t| !t.is_empty())
}

/// Claude Code e Codex: programas que a pessoa já tem, em vez de uma chave de API.
pub fn e_assinatura(p: &Value) -> bool {
    p.get("cli").is_some_and(|c| !c.is_null())
}

/// Em qual grupo da página o provedor aparece.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Grupo {
    Assinaturas,
    ChavesDeApi,
    NoComputador,
}

/// `nuvem: false` vale para este computador e para a rede local; o resto sai para a internet.
pub fn grupo_do_provedor(p: &Value) -> Grupo {
    if e_assinatura(p) {
        Grupo::Assinaturas
    } else if p["nuvem"].as_bool() == Some(false) {
        Grupo::NoComputador
    } else {
        Grupo::ChavesDeApi
    }
}

/// O selo de estado: o que falta para o provedor funcionar.
pub fn estado_provedor(p: &Value) -> (&'static str, Tom) {
    if e_assinatura(p) {
        let cli = &p["cli"];
        if cli["instalado"].as_bool() != Some(true) {
            return ("Não instalado", Tom::Aviso);
        }
        if cli["logado"].as_bool() != Some(true) {
            return ("Falta entrar", Tom::Aviso);
        }
        return ("Pronto", Tom::Ok);
    }
    if p["precisa_chave"].as_bool() == Some(true) && p["tem_chave"].as_bool() != Some(true) {
        return ("Sem chave", Tom::Neutro);
    }
    ("Pronto", Tom::Ok)
}

/// Os selos do cabeçalho de um provedor, da esquerda para a direita.
pub fn selos(p: &Value) -> Vec<(&'static str, Tom)> {
    let mut selos = vec![estado_provedor(p)];
    if p["experimental"].as_bool() == Some(true) {
        selos.push(("Experimental", Tom::Neutro));
    }
    selos
}

/// O nome do cabeçalho. Nas assinaturas o catálogo explica entre parênteses ("Claude Code (sua
/// assinatura)"); aqui isso já está dito pelo grupo e pela descrição.
pub fn titulo_provedor(p: &Value) -> String {
    let nome = texto(p, "nome")
        .or_else(|| texto(p, "id"))
        .unwrap_or("Provedor");
    if e_assinatura(p) {
        if let Some((curto, _)) = nome.split_once('(') {
            return curto.trim().to_string();
        }
    }
    nome.to_string()
}

/// A linha de baixo do cabeçalho: para que serve o provedor.
pub fn subtitulo_provedor(p: &Value) -> String {
    match texto(p, "descricao") {
        Some(d) => d.to_string(),
        None if p["personalizado"].as_bool() == Some(true) => "Adicionado por você".into(),
        None => String::new(),
    }
}

/// Texto para um rótulo com marcação Pango (os subtítulos das linhas aceitam).
pub fn escapar_markup(t: &str) -> String {
    t.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Onde a chave está guardada, ou "" se não sabemos.
fn onde_esta_a_chave(fonte: &str) -> &'static str {
    match fonte {
        "keyring" => "guardada no chaveiro do sistema",
        "arquivo" => "guardada em um arquivo seu",
        "externo" => "lida de um arquivo que você configurou",
        "env" => "vem de uma variável de ambiente",
        _ => "",
    }
}

/// A chave abreviada, em letra de máquina, e onde ela fica. É marcação Pango: já escapada.
pub fn subtitulo_chave(p: &Value) -> String {
    let mascara = texto(p, "chave_mascara").map(|m| format!("<tt>{}</tt>", escapar_markup(m)));
    let onde = onde_esta_a_chave(p["fonte_chave"].as_str().unwrap_or(""));
    match (mascara, onde) {
        (Some(m), "") => m,
        (Some(m), onde) => format!("{m} · {onde}"),
        (None, "") => "Chave salva".into(),
        (None, onde) => format!("Chave {onde}"),
    }
}

/// O que a linha da chave diz enquanto não há chave.
pub fn dica_sem_chave(keyring: bool) -> &'static str {
    if keyring {
        "Cole a chave abaixo. Ela fica guardada no chaveiro do sistema."
    } else {
        "Cole a chave abaixo. Não achei um chaveiro no sistema: antes de guardar em arquivo, o Clippit pergunta."
    }
}

/// Só se remove o que o Clippit guardou (chaveiro ou arquivo dele). A chave de uma variável de ambiente ou de
/// um arquivo que a pessoa configurou (`auth.arquivo`, agenix…) não é nossa: dá para trocar por uma salva,
/// mas "Remover" não faria nada.
pub fn chave_removivel(p: &Value) -> bool {
    !matches!(p["fonte_chave"].as_str(), Some("env" | "externo"))
}

/// Linha "Programa" de uma assinatura: onde ele está e qual a versão.
pub fn subtitulo_programa(cli: &Value) -> String {
    if cli["instalado"].as_bool() != Some(true) {
        return "Não achei o programa neste computador".into();
    }
    let mut partes = vec!["Instalado".to_string()];
    if let Some(v) = texto(cli, "versao") {
        partes.push(format!("versão {v}"));
    }
    if let Some(o) = texto(cli, "origem") {
        partes.push(o.to_string());
    }
    partes.join(" · ")
}

/// Linha "Conta" de uma assinatura.
pub fn subtitulo_conta(cli: &Value) -> String {
    if cli["instalado"].as_bool() != Some(true) {
        return "Instale o programa para entrar na conta".into();
    }
    if cli["logado"].as_bool() != Some(true) {
        return "Você ainda não entrou na conta".into();
    }
    match texto(cli, "conta") {
        Some("chave de API") => {
            "Conectado com uma chave de API: a cobrança vai para a API, não para a assinatura"
                .into()
        }
        Some(conta) => format!("Conectado com {conta}"),
        None => "Conectado".into(),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EstadoTeste {
    Rodando,
    Funcionou,
    Falhou,
}

/// O último "Testar conexão" de um provedor.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Teste {
    pub estado: EstadoTeste,
    pub texto: String,
}

impl Teste {
    pub fn rodando() -> Self {
        Self {
            estado: EstadoTeste::Rodando,
            texto: "Testando…".into(),
        }
    }

    /// A resposta de `--provedor-testar` (`{"ok": true, "mensagem": "…"}`); `Null` quando o
    /// `clippit-correct` não respondeu, e então vale `sem_resposta`.
    pub fn do_backend(v: &Value, sem_resposta: &str) -> Self {
        if v.is_null() {
            return Self {
                estado: EstadoTeste::Falhou,
                texto: sem_resposta.into(),
            };
        }
        let ok = v["ok"].as_bool() == Some(true);
        let mensagem = texto(v, "mensagem")
            .or_else(|| texto(v, "erro"))
            .unwrap_or(if ok { "Funcionou" } else { "Sem resposta" });
        Self {
            estado: if ok {
                EstadoTeste::Funcionou
            } else {
                EstadoTeste::Falhou
            },
            texto: mensagem.into(),
        }
    }
}

/// A linha "Testar conexão": o resultado, ou o que o teste confere.
pub fn subtitulo_teste(teste: Option<&Teste>, p: &Value) -> String {
    match teste {
        Some(t) => t.texto.clone(),
        None if p["precisa_chave"].as_bool() == Some(true) => "Confere se a chave funciona".into(),
        None => "Confere se o servidor responde".into(),
    }
}

/// O selo ao lado do botão "Testar", depois do primeiro teste.
pub fn selo_teste(teste: Option<&Teste>) -> Option<(&'static str, Tom)> {
    match teste.map(|t| t.estado) {
        Some(EstadoTeste::Funcionou) => Some(("Funcionou", Tom::Ok)),
        Some(EstadoTeste::Falhou) => Some(("Não funcionou", Tom::Aviso)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::ia_ref::parse_json_resposta;
    use serde_json::json;

    // Resposta real do backend (`clippit-correct --provedores`); o teste `test_comandos.py` confere
    // que o backend continua produzindo esta forma.
    const PROVEDORES: &str = include_str!("../../../tests/fixtures/provedores.json");

    fn do_backend(id: &str) -> Value {
        parse_json_resposta(PROVEDORES)["provedores"]
            .as_array()
            .and_then(|todos| todos.iter().find(|p| p["id"] == id))
            .unwrap_or_else(|| panic!("o exemplo do backend não tem o provedor {id}"))
            .clone()
    }

    #[test]
    fn estado_de_quem_usa_chave() {
        let sem = json!({"precisa_chave": true, "tem_chave": false});
        assert_eq!(estado_provedor(&sem), ("Sem chave", Tom::Neutro));
        let com = json!({"precisa_chave": true, "tem_chave": true});
        assert_eq!(estado_provedor(&com), ("Pronto", Tom::Ok));
        let local = json!({"precisa_chave": false, "tem_chave": false});
        assert_eq!(estado_provedor(&local), ("Pronto", Tom::Ok));
    }

    #[test]
    fn estado_das_assinaturas() {
        let sem_programa = json!({"cli": {"instalado": false, "logado": false}});
        assert_eq!(
            estado_provedor(&sem_programa),
            ("Não instalado", Tom::Aviso)
        );
        let sem_conta = json!({"cli": {"instalado": true, "logado": false}});
        assert_eq!(estado_provedor(&sem_conta), ("Falta entrar", Tom::Aviso));
        let pronto = json!({"cli": {"instalado": true, "logado": true}});
        assert_eq!(estado_provedor(&pronto), ("Pronto", Tom::Ok));
    }

    #[test]
    fn estado_como_o_backend_manda() {
        let estado = |id: &str| estado_provedor(&do_backend(id)).0;
        assert_eq!(estado("openrouter"), "Sem chave");
        assert_eq!(estado("openai"), "Pronto");
        assert_eq!(estado("groq"), "Pronto");
        assert_eq!(estado("ollama"), "Pronto");
        assert_eq!(estado("cli-claude"), "Pronto");
        assert_eq!(estado("cli-codex"), "Não instalado");
    }

    #[test]
    fn cada_provedor_no_seu_grupo() {
        let grupo = |id: &str| grupo_do_provedor(&do_backend(id));
        assert_eq!(grupo("cli-claude"), Grupo::Assinaturas);
        assert_eq!(grupo("cli-codex"), Grupo::Assinaturas);
        assert_eq!(grupo("openrouter"), Grupo::ChavesDeApi);
        assert_eq!(grupo("groq"), Grupo::ChavesDeApi);
        // Rodam aqui ou na rede da casa: não saem para a internet.
        assert_eq!(grupo("ollama"), Grupo::NoComputador);
        assert_eq!(grupo("casa"), Grupo::NoComputador);
        // Sem a informação, vale o mais cauteloso: trata como nuvem.
        assert_eq!(grupo_do_provedor(&json!({"id": "x"})), Grupo::ChavesDeApi);
    }

    #[test]
    fn selos_do_cabecalho() {
        assert_eq!(
            selos(&do_backend("cli-codex")),
            [("Não instalado", Tom::Aviso), ("Experimental", Tom::Neutro)]
        );
        assert_eq!(selos(&do_backend("groq")), [("Pronto", Tom::Ok)]);
        assert_eq!(
            selos(&do_backend("openrouter")),
            [("Sem chave", Tom::Neutro)]
        );
    }

    #[test]
    fn titulos_e_descricoes() {
        assert_eq!(titulo_provedor(&do_backend("cli-claude")), "Claude Code");
        assert_eq!(titulo_provedor(&do_backend("cli-codex")), "Codex");
        // Fora das assinaturas o parêntese faz parte do nome ("Anthropic (Claude)").
        let anthropic = json!({"id": "anthropic", "nome": "Anthropic (Claude)"});
        assert_eq!(titulo_provedor(&anthropic), "Anthropic (Claude)");
        assert_eq!(titulo_provedor(&json!({"id": "x"})), "x");
        assert_eq!(titulo_provedor(&json!({})), "Provedor");
        assert_eq!(
            subtitulo_provedor(&do_backend("groq")),
            "Inferência muito rápida (tem plano gratuito)."
        );
        assert_eq!(
            subtitulo_provedor(&do_backend("casa")),
            "Adicionado por você"
        );
        assert_eq!(subtitulo_provedor(&json!({"descricao": ""})), "");
    }

    #[test]
    fn chave_abreviada_e_onde_ela_fica() {
        let p = do_backend("openai");
        assert_eq!(
            subtitulo_chave(&p),
            "<tt>sk-pro********a1b2</tt> · guardada no chaveiro do sistema"
        );
        assert!(chave_removivel(&p));
        let env = do_backend("groq");
        assert_eq!(
            subtitulo_chave(&env),
            "<tt>gsk_Ab********9f2c</tt> · vem de uma variável de ambiente"
        );
        assert!(!chave_removivel(&env));
        // Arquivo do `auth.arquivo` (agenix…): o Clippit só lê, então não oferece "Remover".
        let externo = json!({"chave_mascara": "sk-ext********0001", "fonte_chave": "externo"});
        assert_eq!(
            subtitulo_chave(&externo),
            "<tt>sk-ext********0001</tt> · lida de um arquivo que você configurou"
        );
        assert!(!chave_removivel(&externo));
        // Backend sem a abreviação (versão antiga): ainda diz onde está.
        let antigo = json!({"fonte_chave": "arquivo"});
        assert_eq!(subtitulo_chave(&antigo), "Chave guardada em um arquivo seu");
        assert_eq!(subtitulo_chave(&json!({})), "Chave salva");
        assert_eq!(
            subtitulo_chave(&json!({"chave_mascara": "ab********cd"})),
            "<tt>ab********cd</tt>"
        );
    }

    #[test]
    fn marcacao_nao_vaza_para_o_texto() {
        assert_eq!(escapar_markup("a<b>&c"), "a&lt;b&gt;&amp;c");
        let p = json!({"chave_mascara": "<b>x</b>", "fonte_chave": "keyring"});
        assert!(subtitulo_chave(&p).starts_with("<tt>&lt;b&gt;x&lt;/b&gt;</tt>"));
    }

    #[test]
    fn dica_da_chave_diz_onde_ela_vai_ficar() {
        assert!(dica_sem_chave(true).contains("chaveiro do sistema"));
        // Sem chaveiro o Clippit pergunta antes de gravar em arquivo (é o que `salvar_chave` faz).
        assert!(dica_sem_chave(false).contains("pergunta"));
    }

    #[test]
    fn linha_do_programa() {
        let claude = &do_backend("cli-claude")["cli"];
        assert_eq!(
            subtitulo_programa(claude),
            "Instalado · versão 2.1.330 · ~/.local/bin"
        );
        assert_eq!(subtitulo_programa(&json!({"instalado": true})), "Instalado");
        let codex = &do_backend("cli-codex")["cli"];
        assert_eq!(
            subtitulo_programa(codex),
            "Não achei o programa neste computador"
        );
    }

    #[test]
    fn linha_da_conta() {
        let claude = &do_backend("cli-claude")["cli"];
        assert_eq!(subtitulo_conta(claude), "Conectado com claude.ai");
        let codex = &do_backend("cli-codex")["cli"];
        assert_eq!(
            subtitulo_conta(codex),
            "Instale o programa para entrar na conta"
        );
        assert_eq!(
            subtitulo_conta(&json!({"instalado": true, "logado": false})),
            "Você ainda não entrou na conta"
        );
        assert_eq!(
            subtitulo_conta(&json!({"instalado": true, "logado": true})),
            "Conectado"
        );
        assert_eq!(
            subtitulo_conta(&json!({"instalado": true, "logado": true, "conta": "chave de API"})),
            "Conectado com uma chave de API: a cobrança vai para a API, não para a assinatura"
        );
    }

    #[test]
    fn resultado_do_teste_de_conexao() {
        let t = |v: Value| Teste::do_backend(&v, "sem resposta");
        let bom =
            t(json!({"ok": true, "mensagem": "Chave válida (plano gratuito).", "detalhes": {}}));
        assert_eq!(bom.estado, EstadoTeste::Funcionou);
        assert_eq!(bom.texto, "Chave válida (plano gratuito).");
        let ruim = t(json!({"ok": false, "mensagem": "Salve a chave de OpenAI antes de testar."}));
        assert_eq!(ruim.estado, EstadoTeste::Falhou);
        assert_eq!(ruim.texto, "Salve a chave de OpenAI antes de testar.");
        // Erro do próprio painel/backend, sem o campo `mensagem`.
        assert_eq!(t(json!({"ok": false, "erro": "Falhou."})).texto, "Falhou.");
        assert_eq!(t(json!({"ok": true})).texto, "Funcionou");
        assert_eq!(t(json!({})).texto, "Sem resposta");
        // `clippit-correct` não respondeu: a página mostra a mensagem que ela mesma escolheu.
        let mudo = t(Value::Null);
        assert_eq!(
            (mudo.estado, mudo.texto.as_str()),
            (EstadoTeste::Falhou, "sem resposta")
        );
    }

    #[test]
    fn linha_do_teste_e_selo() {
        let nuvem = do_backend("openai");
        let local = do_backend("ollama");
        assert_eq!(subtitulo_teste(None, &nuvem), "Confere se a chave funciona");
        assert_eq!(
            subtitulo_teste(None, &local),
            "Confere se o servidor responde"
        );
        let rodando = Teste::rodando();
        assert_eq!(subtitulo_teste(Some(&rodando), &nuvem), "Testando…");
        assert_eq!(selo_teste(None), None);
        assert_eq!(selo_teste(Some(&rodando)), None);
        let bom = Teste::do_backend(&json!({"ok": true, "mensagem": "ok"}), "");
        assert_eq!(selo_teste(Some(&bom)), Some(("Funcionou", Tom::Ok)));
        let ruim = Teste::do_backend(&json!({"ok": false, "mensagem": "x"}), "");
        assert_eq!(selo_teste(Some(&ruim)), Some(("Não funcionou", Tom::Aviso)));
    }
}
