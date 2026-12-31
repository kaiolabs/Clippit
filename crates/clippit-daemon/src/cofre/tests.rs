//! Testes do serviço do cofre: tudo em memória/temporário, com relógio falso e KDF de teste (rápido).

use super::*;
use std::sync::atomic::{AtomicU32, Ordering};

const SENHA: &str = "frase do cofre 1";

// ───────────────────────────── ajudantes ─────────────────────────────

pub(super) struct Pasta(pub(super) PathBuf);

impl Pasta {
    pub(super) fn nova() -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let p = std::env::temp_dir().join(format!(
            "clippit-daemon-cofre-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        std::fs::create_dir_all(&p).unwrap();
        Self(p)
    }

    fn arquivo(&self) -> PathBuf {
        self.0.join("cofre.bin")
    }
}

impl Drop for Pasta {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Relógio que só anda quando o teste manda.
struct RelogioFalso {
    base: Instant,
    avanco: Mutex<Duration>,
}

impl RelogioFalso {
    fn novo() -> Arc<Self> {
        Arc::new(Self {
            base: Instant::now(),
            avanco: Mutex::new(Duration::ZERO),
        })
    }

    fn avancar(&self, s: u64) {
        *self.avanco.lock().unwrap() += Duration::from_secs(s);
    }

    fn como_relogio(self: &Arc<Self>) -> Relogio {
        let r = Arc::clone(self);
        Arc::new(move || r.base + *r.avanco.lock().unwrap())
    }
}

struct Ambiente {
    pasta: Pasta,
    relogio: Arc<RelogioFalso>,
    minutos: Arc<AtomicU32>,
    servico: CofreServico,
}

fn ambiente_com(candidatos: Vec<VaultCandidate>) -> Ambiente {
    let pasta = Pasta::nova();
    let relogio = RelogioFalso::novo();
    let minutos = Arc::new(AtomicU32::new(5));
    let m = Arc::clone(&minutos);
    let servico = CofreServico::com(
        pasta.arquivo(),
        ParamsKdf::SO_PARA_TESTES,
        Box::new(move || m.load(Ordering::SeqCst)),
        Box::new(move || candidatos.clone()),
        relogio.como_relogio(),
    );
    Ambiente {
        pasta,
        relogio,
        minutos,
        servico,
    }
}

fn ambiente() -> Ambiente {
    ambiente_com(Vec::new())
}

fn criar(a: &Ambiente) {
    let r = a.servico.tratar(IpcMessage::VaultCreate {
        passphrase: SENHA.into(),
    });
    assert!(estado(&r).unlocked, "{r:?}");
}

fn estado(r: &IpcResponse) -> Est {
    match r {
        IpcResponse::VaultStatusResponse {
            exists,
            unlocked,
            items,
            auto_lock_minutes,
            locks_in_secs,
        } => Est {
            exists: *exists,
            unlocked: *unlocked,
            items: *items,
            auto_lock_minutes: *auto_lock_minutes,
            locks_in_secs: *locks_in_secs,
        },
        outro => panic!("esperava o estado do cofre, veio {outro:?}"),
    }
}

#[derive(Debug)]
struct Est {
    exists: bool,
    unlocked: bool,
    items: Option<usize>,
    auto_lock_minutes: u32,
    locks_in_secs: Option<u64>,
}

fn codigo(r: &IpcResponse) -> String {
    match r {
        IpcResponse::VaultError { code, .. } => code.clone(),
        outro => panic!("esperava um erro do cofre, veio {outro:?}"),
    }
}

fn mensagem(r: &IpcResponse) -> String {
    match r {
        IpcResponse::VaultError { message, .. } => message.clone(),
        outro => panic!("esperava um erro do cofre, veio {outro:?}"),
    }
}

fn status(a: &Ambiente) -> Est {
    estado(&a.servico.tratar(IpcMessage::VaultStatus))
}

fn destravar(a: &Ambiente, senha: &str) -> IpcResponse {
    a.servico.tratar(IpcMessage::VaultUnlock {
        passphrase: senha.into(),
    })
}

fn guardar(a: &Ambiente, texto: &str, rotulo: &str) -> IpcResponse {
    a.servico.tratar(IpcMessage::VaultAddText {
        text: texto.into(),
        label: rotulo.to_string(),
        origin: "manual".to_string(),
    })
}

fn id_de(r: &IpcResponse) -> String {
    match r {
        IpcResponse::VaultAdded { id, .. } => id.clone(),
        outro => panic!("esperava VaultAdded, veio {outro:?}"),
    }
}

// ───────────────────────────── fluxo completo ─────────────────────────────

#[test]
fn fluxo_completo_criar_guardar_listar_obter_renomear_remover_travar_destravar() {
    let a = ambiente();

    let s = status(&a);
    assert!(!s.exists && !s.unlocked && s.items.is_none());
    assert_eq!(s.auto_lock_minutes, 5);

    criar(&a);
    let s = status(&a);
    assert!(s.exists && s.unlocked);
    assert_eq!(s.items, Some(0));

    let id = id_de(&guardar(&a, "chave-secreta-de-teste", "Minha chave"));
    assert_eq!(status(&a).items, Some(1));

    match a.servico.tratar(IpcMessage::VaultList) {
        IpcResponse::VaultItems { items } => {
            assert_eq!(items.len(), 1);
            assert_eq!(items[0].label, "Minha chave");
            assert_eq!(items[0].origin, "manual");
            assert_eq!(items[0].chars, "chave-secreta-de-teste".chars().count());
            // A listagem nunca traz o conteúdo.
            assert!(!format!("{:?}", items[0]).contains("chave-secreta-de-teste"));
        }
        outro => panic!("{outro:?}"),
    }

    match a.servico.tratar(IpcMessage::VaultGet { id: id.clone() }) {
        IpcResponse::VaultItem { label, text, .. } => {
            assert_eq!(label, "Minha chave");
            assert_eq!(text.expose(), "chave-secreta-de-teste");
        }
        outro => panic!("{outro:?}"),
    }

    assert!(matches!(
        a.servico.tratar(IpcMessage::VaultRename {
            id: id.clone(),
            label: "Novo nome".into()
        }),
        IpcResponse::VaultDone
    ));

    // Texto repetido não duplica.
    match guardar(&a, "chave-secreta-de-teste", "outro rótulo") {
        IpcResponse::VaultAdded { id: id2, duplicate } => {
            assert!(duplicate);
            assert_eq!(id2, id);
        }
        outro => panic!("{outro:?}"),
    }

    assert!(matches!(
        a.servico.tratar(IpcMessage::VaultLock),
        IpcResponse::VaultStatusResponse {
            unlocked: false,
            ..
        }
    ));
    assert_eq!(codigo(&a.servico.tratar(IpcMessage::VaultList)), "locked");
    assert_eq!(
        codigo(&a.servico.tratar(IpcMessage::VaultGet { id: id.clone() })),
        "locked"
    );

    assert_eq!(
        codigo(&destravar(&a, "senha errada 99")),
        "wrong_passphrase"
    );
    assert!(estado(&destravar(&a, SENHA)).unlocked);

    assert!(matches!(
        a.servico.tratar(IpcMessage::VaultRemove { id: id.clone() }),
        IpcResponse::VaultDone
    ));
    assert_eq!(
        codigo(&a.servico.tratar(IpcMessage::VaultGet { id })),
        "not_found"
    );
    assert_eq!(status(&a).items, Some(0));
}

#[test]
fn sem_cofre_as_operacoes_dizem_no_vault_e_travado_diz_locked() {
    let a = ambiente();
    assert_eq!(codigo(&a.servico.tratar(IpcMessage::VaultList)), "no_vault");
    assert_eq!(codigo(&guardar(&a, "x", "y")), "no_vault");
    assert_eq!(codigo(&destravar(&a, SENHA)), "no_vault");
    criar(&a);
    a.servico.tratar(IpcMessage::VaultLock);
    assert_eq!(codigo(&a.servico.tratar(IpcMessage::VaultList)), "locked");
}

#[test]
fn criar_duas_vezes_e_senha_fraca() {
    let a = ambiente();
    let r = a.servico.tratar(IpcMessage::VaultCreate {
        passphrase: "curta".into(),
    });
    assert_eq!(codigo(&r), "weak_passphrase");
    assert!(!status(&a).exists, "senha fraca não pode criar o arquivo");
    criar(&a);
    let r = a.servico.tratar(IpcMessage::VaultCreate {
        passphrase: "outra senha 123".into(),
    });
    assert_eq!(codigo(&r), "vault_exists");
    // O cofre original continua abrindo com a senha original.
    a.servico.tratar(IpcMessage::VaultLock);
    assert!(estado(&destravar(&a, SENHA)).unlocked);
}

#[test]
fn reiniciar_o_daemon_deixa_o_cofre_travado_e_o_arquivo_continua_abrindo() {
    let a = ambiente();
    criar(&a);
    let id = id_de(&guardar(&a, "persistente", "p"));
    // Outro serviço sobre o mesmo arquivo = daemon reiniciado.
    let b = CofreServico::com(
        a.pasta.arquivo(),
        ParamsKdf::SO_PARA_TESTES,
        Box::new(|| 5),
        Box::new(Vec::new),
        a.relogio.como_relogio(),
    );
    let s = estado(&b.tratar(IpcMessage::VaultStatus));
    assert!(s.exists && !s.unlocked);
    assert!(
        estado(&b.tratar(IpcMessage::VaultUnlock {
            passphrase: SENHA.into()
        }))
        .unlocked
    );
    match b.tratar(IpcMessage::VaultGet { id }) {
        IpcResponse::VaultItem { text, .. } => assert_eq!(text.expose(), "persistente"),
        outro => panic!("{outro:?}"),
    }
}

// ───────────────────────────── trava automática ─────────────────────────────

#[test]
fn trava_sozinho_depois_do_tempo_sem_uso() {
    let a = ambiente();
    a.minutos.store(1, Ordering::SeqCst);
    criar(&a);
    guardar(&a, "algo", "x");

    a.relogio.avancar(59);
    assert!(!a.servico.trava_se_inativo());
    assert!(status(&a).unlocked);

    a.relogio.avancar(2);
    assert!(a.servico.trava_se_inativo());
    let s = status(&a);
    assert!(!s.unlocked && s.items.is_none() && s.locks_in_secs.is_none());
    assert_eq!(codigo(&a.servico.tratar(IpcMessage::VaultList)), "locked");
}

#[test]
fn pedido_depois_do_tempo_recebe_locked_mesmo_sem_o_relogio_do_daemon_ter_rodado() {
    let a = ambiente();
    a.minutos.store(1, Ordering::SeqCst);
    criar(&a);
    let id = id_de(&guardar(&a, "algo", "x"));
    a.relogio.avancar(61);
    // Sem chamar `trava_se_inativo`: o próprio pedido percebe que venceu.
    assert_eq!(
        codigo(&a.servico.tratar(IpcMessage::VaultGet { id })),
        "locked"
    );
    assert!(!status(&a).unlocked);
}

#[test]
fn usar_o_cofre_renova_o_prazo_mas_consultar_o_estado_nao() {
    let a = ambiente();
    a.minutos.store(1, Ordering::SeqCst);
    criar(&a);

    a.relogio.avancar(50);
    // Consultar o estado várias vezes não pode manter o cofre aberto.
    assert!(status(&a).unlocked);
    a.relogio.avancar(5);
    let s = status(&a);
    assert!(s.unlocked);
    assert_eq!(s.locks_in_secs, Some(5));

    // Usar renova: lista de novo e passa mais 50 s.
    assert!(matches!(
        a.servico.tratar(IpcMessage::VaultList),
        IpcResponse::VaultItems { .. }
    ));
    a.relogio.avancar(50);
    assert!(status(&a).unlocked);
    a.relogio.avancar(11);
    assert!(!status(&a).unlocked);
}

#[test]
fn contagem_regressiva_no_estado() {
    let a = ambiente();
    a.minutos.store(2, Ordering::SeqCst);
    criar(&a);
    assert_eq!(status(&a).locks_in_secs, Some(120));
    a.relogio.avancar(30);
    assert_eq!(status(&a).locks_in_secs, Some(90));
}

#[test]
fn zero_minutos_nunca_trava_sozinho() {
    let a = ambiente();
    a.minutos.store(0, Ordering::SeqCst);
    criar(&a);
    a.relogio.avancar(7 * 24 * 3600);
    assert!(!a.servico.trava_se_inativo());
    let s = status(&a);
    assert!(s.unlocked);
    assert_eq!(s.auto_lock_minutes, 0);
    assert!(s.locks_in_secs.is_none());
}

#[test]
fn mudar_o_tempo_na_configuracao_vale_na_hora() {
    let a = ambiente();
    a.minutos.store(10, Ordering::SeqCst);
    criar(&a);
    a.relogio.avancar(120);
    assert!(status(&a).unlocked);
    // A pessoa encurta a trava para 1 minuto: como já passaram 2, trava.
    a.minutos.store(1, Ordering::SeqCst);
    assert!(a.servico.trava_se_inativo());
}

// ───────────────────────────── senhas erradas ─────────────────────────────

#[test]
fn tres_erros_nao_fazem_esperar_o_quarto_sim() {
    let a = ambiente();
    criar(&a);
    a.servico.tratar(IpcMessage::VaultLock);
    for _ in 0..3 {
        assert_eq!(
            codigo(&destravar(&a, "senha errada 99")),
            "wrong_passphrase"
        );
    }
    // A quarta ainda é avaliada e errada; a partir dela o cofre faz esperar.
    assert_eq!(
        codigo(&destravar(&a, "senha errada 99")),
        "wrong_passphrase"
    );
    let r = destravar(&a, "senha errada 99");
    assert_eq!(codigo(&r), "rate_limited");
    assert!(mensagem(&r).contains("5 s"), "{}", mensagem(&r));
}

#[test]
fn durante_a_espera_nem_a_senha_certa_e_aceita_e_depois_ela_volta_a_valer() {
    let a = ambiente();
    criar(&a);
    a.servico.tratar(IpcMessage::VaultLock);
    for _ in 0..4 {
        destravar(&a, "senha errada 99");
    }
    assert_eq!(codigo(&destravar(&a, SENHA)), "rate_limited");
    a.relogio.avancar(3);
    let r = destravar(&a, SENHA);
    assert_eq!(codigo(&r), "rate_limited");
    assert!(mensagem(&r).contains("2 s"), "{}", mensagem(&r));

    a.relogio.avancar(3);
    assert!(estado(&destravar(&a, SENHA)).unlocked);

    // Destravar zera a contagem: três erros livres de novo.
    a.servico.tratar(IpcMessage::VaultLock);
    for _ in 0..3 {
        assert_eq!(
            codigo(&destravar(&a, "senha errada 99")),
            "wrong_passphrase"
        );
    }
}

#[test]
fn a_espera_dobra_a_cada_erro_e_tem_teto() {
    let a = ambiente();
    criar(&a);
    a.servico.tratar(IpcMessage::VaultLock);
    let mut esperas = Vec::new();
    for _ in 0..3 {
        destravar(&a, "senha errada 99");
    }
    for _ in 0..12 {
        // Erra a senha de novo assim que a espera passa.
        let r = destravar(&a, "senha errada 99");
        assert_eq!(codigo(&r), "wrong_passphrase");
        let r = destravar(&a, SENHA);
        assert_eq!(codigo(&r), "rate_limited");
        let faltam: u64 = mensagem(&r)
            .split_whitespace()
            .rev()
            .nth(1)
            .and_then(|n| n.parse().ok())
            .unwrap_or_else(|| panic!("mensagem sem tempo: {}", mensagem(&r)));
        esperas.push(faltam);
        a.relogio.avancar(faltam + 1);
    }
    assert_eq!(&esperas[..5], &[5, 10, 20, 40, 80]);
    assert!(esperas.iter().all(|e| *e <= ESPERA_MAXIMA_S), "{esperas:?}");
    assert_eq!(*esperas.last().unwrap(), ESPERA_MAXIMA_S);
}

#[test]
fn tentativas_em_paralelo_nao_furam_o_limite() {
    let a = Arc::new(ambiente());
    criar(&a);
    a.servico.tratar(IpcMessage::VaultLock);
    let mut threads = Vec::new();
    for _ in 0..16 {
        let a = Arc::clone(&a);
        threads.push(std::thread::spawn(move || {
            codigo(&destravar(&a, "senha errada 99"))
        }));
    }
    let resultados: Vec<String> = threads.into_iter().map(|t| t.join().unwrap()).collect();
    let avaliadas = resultados
        .iter()
        .filter(|c| *c == "wrong_passphrase")
        .count();
    let seguradas = resultados.iter().filter(|c| *c == "rate_limited").count();
    // Com o relógio parado, só as 4 primeiras chegam a testar a senha; todas as outras esperam.
    assert_eq!(avaliadas, 4, "{resultados:?}");
    assert_eq!(seguradas, 12, "{resultados:?}");
}

#[test]
fn senha_atual_errada_ao_trocar_conta_como_tentativa_errada() {
    let a = ambiente();
    criar(&a);
    let trocar = |atual: &str, nova: &str| {
        a.servico.tratar(IpcMessage::VaultChangePassphrase {
            current: atual.into(),
            new: nova.into(),
        })
    };
    for _ in 0..4 {
        assert_eq!(
            codigo(&trocar("errada errada", "senha nova 123")),
            "wrong_passphrase"
        );
    }
    assert_eq!(codigo(&trocar(SENHA, "senha nova 123")), "rate_limited");
    a.relogio.avancar(6);
    assert!(matches!(
        trocar(SENHA, "senha nova 123"),
        IpcResponse::VaultDone
    ));
}

#[test]
fn trocar_senha() {
    let a = ambiente();
    criar(&a);
    let id = id_de(&guardar(&a, "segredo", "s"));
    let trocar = |atual: &str, nova: &str| {
        a.servico.tratar(IpcMessage::VaultChangePassphrase {
            current: atual.into(),
            new: nova.into(),
        })
    };
    assert_eq!(codigo(&trocar(SENHA, "curta")), "weak_passphrase");
    assert!(matches!(
        trocar(SENHA, "senha nova 123"),
        IpcResponse::VaultDone
    ));
    // A sessão continua aberta com a chave nova; a senha antiga não vale mais.
    assert!(matches!(
        a.servico.tratar(IpcMessage::VaultGet { id: id.clone() }),
        IpcResponse::VaultItem { .. }
    ));
    a.servico.tratar(IpcMessage::VaultLock);
    assert_eq!(codigo(&destravar(&a, SENHA)), "wrong_passphrase");
    assert!(estado(&destravar(&a, "senha nova 123")).unlocked);
}

#[test]
fn erro_que_nao_e_senha_errada_nao_conta_na_espera() {
    let a = ambiente();
    // Sem cofre: "no_vault" quantas vezes quiser, sem nunca cair em "rate_limited".
    for _ in 0..10 {
        assert_eq!(codigo(&destravar(&a, SENHA)), "no_vault");
    }
    // Arquivo corrompido: "corrupt", também sem espera.
    std::fs::write(a.pasta.arquivo(), b"isto nao e um cofre").unwrap();
    for _ in 0..10 {
        assert_eq!(codigo(&destravar(&a, SENHA)), "corrupt");
    }
}

// ───────────────────────────── exportar e importar ─────────────────────────────

#[test]
fn exportar_e_importar_pelo_servico() {
    let a = ambiente();
    criar(&a);
    guardar(&a, "segredo um", "um");
    guardar(&a, "segredo dois", "dois");
    let arq = a.pasta.0.join("copia.cofre");
    let exportar = |caminho: &str| {
        a.servico.tratar(IpcMessage::VaultExport {
            path: caminho.to_string(),
            passphrase: "senha da copia 1".into(),
        })
    };
    assert!(matches!(
        exportar(arq.to_str().unwrap()),
        IpcResponse::VaultDone
    ));
    // Não sobrescreve.
    assert_eq!(codigo(&exportar(arq.to_str().unwrap())), "bad_request");
    // Caminho relativo e vazio são recusados.
    assert_eq!(codigo(&exportar("copia.cofre")), "bad_request");
    assert_eq!(codigo(&exportar("")), "bad_request");
    // Senha de exportação fraca.
    let r = a.servico.tratar(IpcMessage::VaultExport {
        path: a.pasta.0.join("outra.cofre").to_str().unwrap().to_string(),
        passphrase: "curta".into(),
    });
    assert_eq!(codigo(&r), "weak_passphrase");

    // Outro cofre (outra pasta) importa o arquivo.
    let b = ambiente();
    criar(&b);
    guardar(&b, "segredo dois", "ja existia");
    let importar = |senha: &str| {
        b.servico.tratar(IpcMessage::VaultImport {
            path: arq.to_str().unwrap().to_string(),
            passphrase: senha.into(),
        })
    };
    assert_eq!(codigo(&importar("senha errada!!")), "wrong_passphrase");
    match importar("senha da copia 1") {
        IpcResponse::VaultImported { added, skipped } => assert_eq!((added, skipped), (1, 1)),
        outro => panic!("{outro:?}"),
    }
    assert_eq!(status(&b).items, Some(2));
    // Importar com a senha da exportação errada não conta como tentativa de destravar o cofre.
    b.servico.tratar(IpcMessage::VaultLock);
    assert!(estado(&destravar(&b, SENHA)).unlocked);
}

#[test]
fn exportar_e_importar_exigem_cofre_destravado() {
    let a = ambiente();
    criar(&a);
    a.servico.tratar(IpcMessage::VaultLock);
    let r = a.servico.tratar(IpcMessage::VaultExport {
        path: a.pasta.0.join("x.cofre").to_str().unwrap().to_string(),
        passphrase: "senha da copia 1".into(),
    });
    assert_eq!(codigo(&r), "locked");
    let r = a.servico.tratar(IpcMessage::VaultImport {
        path: a.pasta.0.join("x.cofre").to_str().unwrap().to_string(),
        passphrase: "senha da copia 1".into(),
    });
    assert_eq!(codigo(&r), "locked");
}

#[test]
fn importar_arquivo_inexistente_ou_lixo() {
    let a = ambiente();
    criar(&a);
    let importar = |caminho: PathBuf| {
        a.servico.tratar(IpcMessage::VaultImport {
            path: caminho.to_str().unwrap().to_string(),
            passphrase: "senha da copia 1".into(),
        })
    };
    assert_eq!(
        codigo(&importar(a.pasta.0.join("nao-existe.cofre"))),
        "no_vault"
    );
    let lixo = a.pasta.0.join("lixo.cofre");
    std::fs::write(&lixo, b"qualquer coisa").unwrap();
    assert_eq!(codigo(&importar(lixo)), "corrupt");
}

// ───────────────────────────── limites e contrato ─────────────────────────────

#[test]
fn limites_do_cofre_viram_codigos_estaveis() {
    let a = ambiente();
    criar(&a);
    assert_eq!(codigo(&guardar(&a, "", "x")), "bad_request");
    assert_eq!(
        codigo(&guardar(&a, &"a".repeat(129 * 1024), "x")),
        "too_large"
    );
    let r = a.servico.tratar(IpcMessage::VaultAddText {
        text: "ok".into(),
        label: "x".into(),
        origin: "inventada".into(),
    });
    assert_eq!(codigo(&r), "bad_request");
    assert_eq!(
        codigo(&a.servico.tratar(IpcMessage::VaultRename {
            id: "nao-existe".into(),
            label: "x".into()
        })),
        "not_found"
    );
    assert_eq!(
        codigo(&a.servico.tratar(IpcMessage::VaultRemove {
            id: "nao-existe".into()
        })),
        "not_found"
    );
}

#[test]
fn pedido_que_nao_e_do_cofre_e_recusado() {
    let a = ambiente();
    assert_eq!(codigo(&a.servico.tratar(IpcMessage::Ping)), "bad_request");
}

#[test]
fn nenhuma_resposta_de_erro_contem_o_conteudo_nem_as_senhas() {
    let a = ambiente();
    let segredo = "SEGREDO-que-nunca-pode-aparecer-777";
    let senha_nova = "SENHA-nova-que-nunca-pode-aparecer-888";
    criar(&a);
    let id = id_de(&guardar(&a, segredo, "rotulo-secreto-999"));
    let mut respostas = vec![
        a.servico.tratar(IpcMessage::VaultChangePassphrase {
            current: "errada errada 1".into(),
            new: senha_nova.into(),
        }),
        a.servico.tratar(IpcMessage::VaultChangePassphrase {
            current: SENHA.into(),
            new: "x".into(),
        }),
        a.servico.tratar(IpcMessage::VaultGet {
            id: "nao-existe".into(),
        }),
        guardar(&a, segredo, "outro"),
        a.servico.tratar(IpcMessage::VaultExport {
            path: "relativo.cofre".into(),
            passphrase: senha_nova.into(),
        }),
        a.servico.tratar(IpcMessage::VaultImport {
            path: "/nao/existe/mesmo.cofre".into(),
            passphrase: senha_nova.into(),
        }),
    ];
    a.servico.tratar(IpcMessage::VaultLock);
    respostas.push(destravar(&a, senha_nova));
    respostas.push(a.servico.tratar(IpcMessage::VaultGet { id }));
    for r in &respostas {
        // `Debug` do Secret é redigido; a mensagem de erro é texto livre e é onde um vazamento apareceria.
        let texto = format!("{r:?}");
        for proibido in [segredo, senha_nova, SENHA, "rotulo-secreto-999"] {
            assert!(!texto.contains(proibido), "vazou {proibido:?} em {texto}");
        }
    }
}

#[test]
fn arquivo_do_cofre_e_privado() {
    use std::os::unix::fs::PermissionsExt;
    let a = ambiente();
    criar(&a);
    guardar(&a, "algo", "x");
    let modo = std::fs::metadata(a.pasta.arquivo())
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(modo, 0o600);
}

#[test]
#[cfg(target_os = "linux")]
fn proteger_memoria_desliga_o_dumpable() {
    /// A flag é do processo inteiro, e os outros testes rodam nele ao mesmo tempo: devolve o valor de antes ao
    /// sair (inclusive se uma conferência falhar), para ninguém herdar o core dump desligado.
    struct Devolve(libc::c_int);
    impl Drop for Devolve {
        fn drop(&mut self) {
            // SAFETY: só muda a flag do próprio processo, de volta ao que ela era.
            unsafe { libc::prctl(libc::PR_SET_DUMPABLE, self.0 as libc::c_ulong, 0, 0, 0) };
        }
    }
    // SAFETY: só lê a flag do próprio processo.
    let antes = unsafe { libc::prctl(libc::PR_GET_DUMPABLE, 0, 0, 0, 0) };
    let _devolve = Devolve(antes);

    proteger_memoria_do_processo();
    // SAFETY: só lê a flag do próprio processo.
    let dumpable = unsafe { libc::prctl(libc::PR_GET_DUMPABLE, 0, 0, 0, 0) };
    assert_eq!(dumpable, 0);
}

#[test]
#[cfg(target_os = "macos")]
fn proteger_memoria_desliga_core_dumps_no_macos() {
    const CHILD: &str = "CLIPPIT_TEST_CORE_DUMP_CHILD";
    if std::env::var_os(CHILD).is_some() {
        proteger_memoria_do_processo();
        let mut limite = libc::rlimit {
            rlim_cur: libc::RLIM_INFINITY,
            rlim_max: libc::RLIM_INFINITY,
        };
        assert_eq!(
            unsafe { libc::getrlimit(libc::RLIMIT_CORE, &mut limite) },
            0
        );
        assert_eq!(limite.rlim_cur, 0);
        assert_eq!(limite.rlim_max, 0);
        return;
    }
    // Limite irreversível: só o processo filho muda seus limites, não a suíte de testes.
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "cofre::tests::proteger_memoria_desliga_core_dumps_no_macos",
        ])
        .env(CHILD, "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn o_servico_de_producao_usa_o_kdf_padrao() {
    // `CofreServico::novo` é o que o daemon usa de verdade. Todos os outros testes injetam o KDF rápido: sem este,
    // trocar `PADRAO` por `SO_PARA_TESTES` em `novo` deixaria tudo verde e os cofres novos com derivação trivial.
    // Só lê o campo: nada é criado nem gravado no caminho de produção.
    let historico = Arc::new(Mutex::new(HistoryManager::new_in_memory(10).unwrap()));
    let servico = CofreServico::novo(historico);
    assert_eq!(servico.kdf, ParamsKdf::PADRAO);
    assert_ne!(servico.kdf, ParamsKdf::SO_PARA_TESTES);
}

// ───────────────────────────── sugestões ─────────────────────────────

pub(super) fn chave_falsa(prefixo: &str, miolo: &str) -> String {
    // Montada em tempo de execução: nada que pareça uma chave de verdade aparece no código-fonte.
    [prefixo, miolo].concat()
}

#[test]
fn mascarar_mostra_so_as_pontas() {
    assert_eq!(
        mascarar(&chave_falsa("sk-", "or-v1-0123456789abcdef")),
        "sk••••ef"
    );
    assert_eq!(mascarar("abcdefghij"), "a••••j");
    assert_eq!(mascarar("abc"), "••••");
    assert_eq!(mascarar(""), "••••");
    // Com acento e emoji: por caractere, nunca no meio de um.
    assert_eq!(mascarar("ação-secreta-🙂🙂🙂-fim"), "aç••••im");
    // Nunca devolve o texto inteiro, mesmo para textos longos.
    let longo = "x".repeat(500);
    assert!(mascarar(&longo).chars().count() <= 8);
}

#[test]
fn candidatos_fixado_antes_do_historico_sem_repetir_o_mesmo_texto() {
    let segredo = chave_falsa("sk-", "or-v1-0123456789abcdef0123456789abcdef");
    let outra = chave_falsa("pi", "na_Ab12Cd34Ef56Gh78Ij90Kl12Mn34Op56");
    let fixados = vec![FixadoTexto {
        id: "p123".to_string(),
        texto: segredo.clone(),
        origem_id: Some(7),
    }];
    let historico = vec![
        (7, segredo.clone()),
        (8, "texto comum que não é segredo".to_string()),
        (9, outra.clone()),
        (10, outra.clone()),
    ];
    let c = candidatos_de(&fixados, &historico);
    assert_eq!(c.len(), 2, "{c:?}");
    assert_eq!(c[0].reference, "p123");
    assert_eq!(c[0].origin, "fixado");
    assert_eq!(c[0].reason, "parece uma chave de API");
    assert_eq!(c[0].chars, segredo.chars().count());
    assert_eq!(c[0].preview, "sk••••ef");
    // O histórico repetido (mesmo texto do fixado) não vira uma segunda sugestão.
    assert_eq!(c[1].reference, "h9");
    assert_eq!(c[1].origin, "historico");
    assert_eq!(c[1].reason, "parece uma chave de acesso");
    // Nenhuma sugestão carrega o texto inteiro.
    let saida = format!("{c:?}");
    assert!(
        !saida.contains(&segredo) && !saida.contains(&outra),
        "{saida}"
    );
}

#[test]
fn candidatos_respeita_o_teto() {
    let historico: Vec<(i64, String)> = (0..(MAX_CANDIDATOS as i64 + 50))
        .map(|i| (i, chave_falsa("sk-", &format!("or-v1-{i:040}"))))
        .collect();
    let c = candidatos_de(&[], &historico);
    assert_eq!(c.len(), MAX_CANDIDATOS);
}

#[test]
fn candidatos_sem_segredo_devolve_lista_vazia() {
    let historico = vec![
        (1, "olá".to_string()),
        (2, "https://exemplo.com/pagina".to_string()),
    ];
    assert!(candidatos_de(&[], &historico).is_empty());
}

#[test]
fn candidatos_nao_exigem_senha_nem_cofre() {
    let sugestao = VaultCandidate {
        reference: "h1".into(),
        origin: "historico".into(),
        chars: 40,
        preview: "sk••••ef".into(),
        reason: "parece uma chave de API".into(),
    };
    let a = ambiente_com(vec![sugestao.clone()]);
    match a.servico.tratar(IpcMessage::VaultCandidates) {
        IpcResponse::VaultCandidatesResponse { items } => assert_eq!(items, vec![sugestao]),
        outro => panic!("{outro:?}"),
    }
}

#[test]
fn candidatos_do_historico_de_verdade() {
    // O caminho de produção (`listar_candidatos`) sobre um histórico real em memória.
    use clippit_core::ClipboardEntry;
    let historico = Arc::new(Mutex::new(HistoryManager::new_in_memory(100).unwrap()));
    let segredo = chave_falsa("sk-", "or-v1-0123456789abcdef0123456789abcdef");
    {
        let mut m = historico.lock().unwrap();
        m.add_entry(ClipboardEntry::new_text("texto comum".into()))
            .unwrap();
        m.add_entry(ClipboardEntry::new_text(segredo.clone()))
            .unwrap();
    }
    // Sem fixados: o teste nunca lê os fixados reais de quem está rodando.
    let c = listar_candidatos_com(&historico, &[]);
    assert_eq!(c.len(), 1, "{c:?}");
    assert_eq!(c[0].origin, "historico");
    assert!(c[0].reference.starts_with('h'));
    assert_eq!(c[0].preview, "sk••••ef");
    assert!(!format!("{c:?}").contains(&segredo));
}
