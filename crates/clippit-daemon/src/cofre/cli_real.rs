//! O CLI de verdade (`scripts/clippit-cofre`, em Python) conversando com o serviço de verdade (`CofreServico`)
//! por um `IpcServer` de verdade, num socket de nome único (nunca o do daemon do usuário).
//!
//! É o teste que pega os dois lados discordando do contrato: os testes do Python usam um daemon falso e os do
//! Rust não usam o CLI; aqui um fala com o outro. Sem `python3` no PATH os testes se declaram pulados.

use super::tests::{chave_falsa, Pasta};
use super::*;
use clippit_core::ClipboardEntry;
use clippit_ipc::IpcServer;
use serde_json::Value;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};

fn python_disponivel() -> bool {
    Command::new("python3")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
}

/// Pula o teste (com aviso) se não há Python; devolve `true` quando pode seguir.
fn pode_rodar() -> bool {
    if python_disponivel() {
        return true;
    }
    eprintln!("python3 não encontrado: teste do CLI real pulado");
    false
}

struct Mundo {
    pasta: Pasta,
    dados: PathBuf,
    nome_socket: String,
    historico: Arc<Mutex<HistoryManager>>,
}

impl Mundo {
    fn subir() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let pasta = Pasta::nova();
        let dados = pasta.0.join("dados");
        std::fs::create_dir_all(&dados).unwrap();
        let historico = Arc::new(Mutex::new(
            HistoryManager::new(dados.join("history.db"), 1000).unwrap(),
        ));
        let h = Arc::clone(&historico);
        let servico = Arc::new(CofreServico::com(
            dados.join("cofre.bin"),
            ParamsKdf::SO_PARA_TESTES,
            Box::new(|| 5),
            Box::new(move || listar_candidatos_com(&h, &[])),
            Arc::new(Instant::now),
        ));
        // Nome único: o teste nunca toca o socket do daemon do usuário (`/tmp/clippit.sock`).
        let nome_socket = format!(
            "clippit-teste-cofre-real-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        );
        let s = Arc::clone(&servico);
        let servidor = IpcServer::new(Box::new(move |m| {
            if m.is_vault() {
                s.tratar(m)
            } else {
                IpcResponse::Pong
            }
        }))
        .with_path(nome_socket.clone());
        let listener = servidor.bind().expect("socket do teste");
        std::thread::spawn(move || {
            let _ = servidor.serve(listener);
        });
        Self {
            pasta,
            dados,
            nome_socket,
            historico,
        }
    }

    /// Roda `clippit-cofre <args>` com `stdin` e devolve a última linha da saída, já como JSON.
    fn cli(&self, args: &[&str], stdin: &str) -> Value {
        let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/clippit-cofre");
        let mut filho = Command::new("python3")
            .arg("-I")
            .arg(&script)
            .args(args)
            .env_clear()
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("HOME", &self.pasta.0)
            .env("CLIPPIT_TESTE_ISOLADO", "1")
            .env("CLIPPIT_IPC_PATH", &self.nome_socket)
            .env("CLIPPIT_DATA_DIR", &self.dados)
            .env("XDG_DATA_HOME", &self.pasta.0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .expect("python3");
        filho
            .stdin
            .take()
            .unwrap()
            .write_all(stdin.as_bytes())
            .unwrap();
        let saida = filho.wait_with_output().unwrap();
        let out = String::from_utf8_lossy(&saida.stdout).into_owned();
        let err = String::from_utf8_lossy(&saida.stderr).into_owned();
        assert!(
            saida.status.success(),
            "clippit-cofre {args:?} terminou com erro: {err}\n{out}"
        );
        // Nada de senha ou segredo no stderr.
        assert!(err.trim().is_empty(), "stderr inesperado: {err}");
        let linha = out.lines().last().unwrap_or("");
        serde_json::from_str(linha).unwrap_or_else(|e| panic!("saída não é JSON ({e}): {out}"))
    }

    fn banco_tem(&self, agulha: &str) -> bool {
        let mut caminhos = vec![self.dados.join("history.db")];
        caminhos.push(self.dados.join("history.db-wal"));
        caminhos.iter().any(|c| {
            std::fs::read(c)
                .map(|b| b.windows(agulha.len()).any(|w| w == agulha.as_bytes()))
                .unwrap_or(false)
        })
    }
}

fn codigo_do_erro(v: &Value) -> &str {
    v["erro"]["codigo"].as_str().unwrap_or("")
}

#[test]
fn cli_real_fluxo_completo() {
    if !pode_rodar() {
        return;
    }
    let m = Mundo::subir();
    let senha = "frase do cofre real 1\n";

    let v = m.cli(&["estado"], "");
    assert_eq!(v["existe"], false);
    assert_eq!(v["destravado"], false);
    assert_eq!(v["auto_travar_min"], 5);

    assert_eq!(
        codigo_do_erro(&m.cli(&["criar"], "curta\n")),
        "weak_passphrase"
    );
    let v = m.cli(&["criar"], senha);
    assert_eq!(
        (v["existe"].clone(), v["destravado"].clone()),
        (true.into(), true.into())
    );
    assert_eq!(v["itens"], 0);
    assert_eq!(codigo_do_erro(&m.cli(&["criar"], senha)), "vault_exists");

    let segredo = chave_falsa("sk-", "or-v1-aaaabbbbccccddddeeeeffff00001111");
    let v = m.cli(&["adicionar", "--rotulo", "Minha chave"], &segredo);
    let id = v["id"].as_str().unwrap().to_string();
    assert_eq!(v["duplicado"], false);
    assert_eq!(
        m.cli(&["adicionar", "--rotulo", "Outra"], &segredo)["duplicado"],
        true
    );

    let lista = m.cli(&["listar"], "");
    assert_eq!(lista.as_array().unwrap().len(), 1);
    assert_eq!(lista[0]["rotulo"], "Minha chave");
    assert_eq!(lista[0]["origem"], "manual");
    assert_eq!(lista[0]["caracteres"], segredo.chars().count());
    assert!(
        !lista.to_string().contains(&segredo),
        "a listagem trouxe o conteúdo"
    );

    let obtido = m.cli(&["obter", &id], "");
    assert_eq!(obtido["texto"], segredo.as_str());
    assert_eq!(obtido["rotulo"], "Minha chave");

    assert_eq!(m.cli(&["renomear", &id, "Nome novo"], "")["ok"], true);
    assert_eq!(m.cli(&["listar"], "")[0]["rotulo"], "Nome novo");

    // Travado: nada de listar nem obter.
    assert_eq!(m.cli(&["travar"], "")["destravado"], false);
    assert_eq!(codigo_do_erro(&m.cli(&["listar"], "")), "locked");
    assert_eq!(codigo_do_erro(&m.cli(&["obter", &id], "")), "locked");
    assert_eq!(
        codigo_do_erro(&m.cli(&["destravar"], "senha errada 123\n")),
        "wrong_passphrase"
    );
    assert_eq!(m.cli(&["destravar"], senha)["destravado"], true);

    // Trocar a senha.
    assert_eq!(
        codigo_do_erro(&m.cli(&["trocar-senha"], "errada errada\nsenha nova 456\n")),
        "wrong_passphrase"
    );
    assert_eq!(
        m.cli(&["trocar-senha"], "frase do cofre real 1\nsenha nova 456\n")["ok"],
        true
    );
    m.cli(&["travar"], "");
    assert_eq!(
        codigo_do_erro(&m.cli(&["destravar"], senha)),
        "wrong_passphrase"
    );
    assert_eq!(
        m.cli(&["destravar"], "senha nova 456\n")["destravado"],
        true
    );

    // Exportar, esvaziar e importar de volta.
    let copia = m.pasta.0.join("copia.cofre");
    let copia_s = copia.to_str().unwrap();
    assert_eq!(
        m.cli(&["exportar", copia_s], "senha da copia 789\n")["ok"],
        true
    );
    assert_eq!(
        codigo_do_erro(&m.cli(&["exportar", copia_s], "senha da copia 789\n")),
        "bad_request",
        "exportar não pode sobrescrever"
    );
    assert_eq!(m.cli(&["remover", &id], "")["ok"], true);
    assert_eq!(m.cli(&["listar"], "").as_array().unwrap().len(), 0);
    assert_eq!(
        codigo_do_erro(&m.cli(&["importar", copia_s], "senha errada 000\n")),
        "wrong_passphrase"
    );
    let v = m.cli(&["importar", copia_s], "senha da copia 789\n");
    assert_eq!(
        (v["adicionados"].clone(), v["ignorados"].clone()),
        (1.into(), 0.into())
    );
    let lista = m.cli(&["listar"], "");
    assert_eq!(lista[0]["origem"], "importado");
    assert_eq!(
        m.cli(&["obter", lista[0]["id"].as_str().unwrap()], "")["texto"],
        segredo.as_str()
    );
}

#[test]
fn cli_real_candidatos_e_mover_apagam_o_segredo_do_arquivo_do_banco() {
    if !pode_rodar() {
        return;
    }
    let m = Mundo::subir();
    let segredo = chave_falsa("sk-", "or-v1-1234567890abcdef1234567890abcdef");
    let id_segredo;
    {
        let mut h = m.historico.lock().unwrap();
        h.add_entry(ClipboardEntry::new_text("texto vizinho comum".into()))
            .unwrap();
        id_segredo = h
            .add_entry(ClipboardEntry::new_text(segredo.clone()))
            .unwrap()
            .expect("entrada gravada");
        h.add_entry(ClipboardEntry::new_text("outro vizinho".into()))
            .unwrap();
    }
    assert!(
        m.banco_tem(&segredo),
        "o teste não prova nada se o segredo nem chegou ao banco"
    );

    // Sugestão: só prévia mascarada, nunca o texto.
    let candidatos = m.cli(&["candidatos"], "");
    assert_eq!(candidatos.as_array().unwrap().len(), 1, "{candidatos}");
    assert_eq!(candidatos[0]["ref"], format!("h{id_segredo}"));
    assert_eq!(candidatos[0]["origem"], "historico");
    assert_eq!(candidatos[0]["previa"], "sk••••ef");
    assert!(!candidatos.to_string().contains(&segredo));

    // Sem cofre ainda: mover falha e NÃO apaga nada.
    let ref_h = format!("h{id_segredo}");
    let v = m.cli(&["mover", &ref_h], "");
    assert_eq!(codigo_do_erro(&v), "no_vault", "{v}");
    assert!(m.banco_tem(&segredo));

    m.cli(&["criar"], "frase do cofre real 1\n");
    let v = m.cli(&["mover", &ref_h, "--rotulo", "Chave do OpenRouter"], "");
    assert_eq!(v["apagado_do_historico"], true, "{v}");
    assert_eq!(v["duplicado"], false);

    // Está no cofre...
    let lista = m.cli(&["listar"], "");
    assert_eq!(lista[0]["rotulo"], "Chave do OpenRouter");
    assert_eq!(lista[0]["origem"], "historico");
    assert_eq!(
        m.cli(&["obter", lista[0]["id"].as_str().unwrap()], "")["texto"],
        segredo.as_str()
    );
    // ...e sumiu do histórico E do arquivo do banco (com a conexão do "daemon" ainda aberta).
    assert!(
        !m.banco_tem(&segredo),
        "o segredo continua legível no history.db ou no -wal depois de mover"
    );
    let restantes: Vec<String> = m
        .historico
        .lock()
        .unwrap()
        .get_recent(10)
        .unwrap()
        .into_iter()
        .filter_map(|e| e.content_text)
        .collect();
    assert_eq!(restantes.len(), 2, "{restantes:?}");
    assert!(restantes.contains(&"texto vizinho comum".to_string()));
    assert!(restantes.contains(&"outro vizinho".to_string()));
    // Já não é mais sugestão.
    assert_eq!(m.cli(&["candidatos"], "").as_array().unwrap().len(), 0);
    // E o texto nunca apareceu em nenhuma saída do CLI (as asserções de stderr vazio estão em `cli`).
}

#[test]
fn cli_real_daemon_desligado_e_isolamento() {
    if !pode_rodar() {
        return;
    }
    let m = Mundo::subir();
    // O mesmo CLI apontando para um nome em que ninguém escuta.
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../scripts/clippit-cofre");
    let saida = Command::new("python3")
        .arg("-I")
        .arg(&script)
        .arg("estado")
        .env_clear()
        .env("CLIPPIT_TESTE_ISOLADO", "1")
        .env("CLIPPIT_IPC_PATH", format!("{}-ninguem", m.nome_socket))
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&saida.stdout).unwrap();
    assert_eq!(codigo_do_erro(&v), "daemon_offline");

    // Em teste isolado, sem CLIPPIT_IPC_PATH o CLI se recusa a procurar o daemon de verdade.
    let saida = Command::new("python3")
        .arg("-I")
        .arg(&script)
        .arg("estado")
        .env_clear()
        .env("CLIPPIT_TESTE_ISOLADO", "1")
        .output()
        .unwrap();
    let v: Value = serde_json::from_slice(&saida.stdout).unwrap();
    assert_eq!(codigo_do_erro(&v), "bad_request");
}
