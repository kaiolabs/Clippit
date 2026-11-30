//! Formato do arquivo do cofre: cabeçalho + XChaCha20-Poly1305 sobre o conteúdo (com preenchimento).
//!
//! ```text
//! 0   "CLPV"                 4 bytes   assinatura
//! 4   versão                 1 byte    (1)
//! 5   KDF                    1 byte    (1 = Argon2id v1.3)
//! 6   memória (KiB)          4 bytes   little-endian
//! 10  passadas               4 bytes   little-endian
//! 14  paralelismo            1 byte
//! 15  sal                    16 bytes
//! 31  nonce                  24 bytes  (novo a cada gravação)
//! 55  tamanho do cifrado     4 bytes   little-endian
//! 59  cifrado                N bytes   (conteúdo + etiqueta de 16 bytes)
//! ```
//!
//! O cabeçalho (bytes 0..55) entra como dado autenticado: trocar qualquer parâmetro do KDF, o sal ou a versão
//! faz a abertura falhar. O conteúdo é `[tamanho u32][JSON][zeros]` preenchido até múltiplos de 4 KiB, para o
//! tamanho do arquivo não revelar quantos segredos existem nem o tamanho de cada um.

use argon2::{Algorithm, Argon2, Params, Version};
use chacha20poly1305::aead::{Aead, AeadCore, KeyInit, OsRng, Payload};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};
use zeroize::Zeroizing;

use super::ErroCofre;

pub const MAGIC: &[u8; 4] = b"CLPV";
pub const VERSAO: u8 = 1;
pub const KDF_ARGON2ID: u8 = 1;
pub const TAM_SAL: usize = 16;
pub const TAM_NONCE: usize = 24;
pub const TAM_CHAVE: usize = 32;
const TAM_ETIQUETA: usize = 16;
/// Bytes do cabeçalho autenticado (tudo antes do tamanho do cifrado).
pub const TAM_CABECALHO: usize = 4 + 1 + 1 + 4 + 4 + 1 + TAM_SAL + TAM_NONCE;
/// Cabeçalho + o campo de tamanho do cifrado.
const INICIO_CIFRADO: usize = TAM_CABECALHO + 4;
/// O conteúdo é preenchido até múltiplos deste tamanho.
pub const BLOCO: usize = 4096;
/// Maior arquivo de cofre aceito (um arquivo maior é lixo ou ataque).
pub const MAX_ARQUIVO: usize = 16 * 1024 * 1024;

/// Tetos do que o cabeçalho de um arquivo pode pedir ao Argon2id. O cofre criado pelo Clippit usa `PADRAO` (64 MiB,
/// 3 passadas, 1 faixa): os tetos deixam folga para o formato subir os parâmetros no futuro, mas não os mil e
/// poucos MiB que um arquivo adulterado poderia pedir.
const MAX_MEMORIA_KIB: u32 = 256 * 1024;
const MAX_PASSADAS: u32 = 10;
const MAX_PARALELISMO: u8 = 4;

/// Parâmetros do Argon2id guardados no cabeçalho.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ParamsKdf {
    pub memoria_kib: u32,
    pub passadas: u32,
    pub paralelismo: u8,
}

impl ParamsKdf {
    /// 64 MiB, 3 passadas, 1 faixa: algumas centenas de milissegundos num notebook.
    pub const PADRAO: Self = Self {
        memoria_kib: 64 * 1024,
        passadas: 3,
        paralelismo: 1,
    };

    /// Parâmetros baixíssimos, só para testes rápidos (nunca use em produção).
    pub const SO_PARA_TESTES: Self = Self {
        memoria_kib: 64,
        passadas: 1,
        paralelismo: 1,
    };

    /// Um arquivo adulterado (ou um backup entregue por outra pessoa) não pode pedir gigabytes de memória nem
    /// horas de CPU: a derivação roda a cada tentativa de senha, antes de qualquer conferência.
    fn dentro_dos_limites(&self) -> bool {
        (8..=MAX_MEMORIA_KIB).contains(&self.memoria_kib)
            && (1..=MAX_PASSADAS).contains(&self.passadas)
            && (1..=MAX_PARALELISMO).contains(&self.paralelismo)
            && self.memoria_kib >= 8 * u32::from(self.paralelismo)
    }
}

/// Cabeçalho lido do arquivo (sem a chave).
#[derive(Debug, Clone)]
pub struct Cabecalho {
    pub kdf: ParamsKdf,
    pub sal: [u8; TAM_SAL],
    pub nonce: [u8; TAM_NONCE],
}

pub fn derivar_chave(
    senha: &[u8],
    sal: &[u8; TAM_SAL],
    kdf: &ParamsKdf,
) -> Result<Zeroizing<[u8; TAM_CHAVE]>, ErroCofre> {
    if !kdf.dentro_dos_limites() {
        return Err(ErroCofre::Corrompido(
            "parâmetros de derivação fora dos limites",
        ));
    }
    let params = Params::new(
        kdf.memoria_kib,
        kdf.passadas,
        u32::from(kdf.paralelismo),
        Some(TAM_CHAVE),
    )
    .map_err(|_| ErroCofre::Corrompido("parâmetros de derivação inválidos"))?;
    let argon = Argon2::new(Algorithm::Argon2id, Version::V0x13, params);
    let mut chave = Zeroizing::new([0u8; TAM_CHAVE]);
    argon
        .hash_password_into(senha, sal, chave.as_mut())
        .map_err(|_| ErroCofre::Corrompido("a derivação da chave falhou"))?;
    Ok(chave)
}

/// Sorteia um sal novo.
pub fn novo_sal() -> [u8; TAM_SAL] {
    use chacha20poly1305::aead::rand_core::RngCore;
    let mut sal = [0u8; TAM_SAL];
    OsRng.fill_bytes(&mut sal);
    sal
}

/// Monta `[tamanho u32][conteúdo][zeros]` até um múltiplo de `BLOCO`.
fn preencher(claro: &[u8]) -> Result<Zeroizing<Vec<u8>>, ErroCofre> {
    let tam = u32::try_from(claro.len()).map_err(|_| ErroCofre::GrandeDemais)?;
    let total = (4 + claro.len()).div_ceil(BLOCO).max(1) * BLOCO;
    let mut quadro = Zeroizing::new(Vec::with_capacity(total));
    quadro.extend_from_slice(&tam.to_le_bytes());
    quadro.extend_from_slice(claro);
    quadro.resize(total, 0);
    Ok(quadro)
}

/// Cifra `claro` e devolve o arquivo inteiro (cabeçalho + cifrado). O nonce é novo a cada chamada.
pub fn selar(
    chave: &[u8; TAM_CHAVE],
    sal: &[u8; TAM_SAL],
    kdf: &ParamsKdf,
    claro: &[u8],
) -> Result<Vec<u8>, ErroCofre> {
    let nonce = XChaCha20Poly1305::generate_nonce(&mut OsRng);

    let mut cabecalho = Vec::with_capacity(TAM_CABECALHO);
    cabecalho.extend_from_slice(MAGIC);
    cabecalho.push(VERSAO);
    cabecalho.push(KDF_ARGON2ID);
    cabecalho.extend_from_slice(&kdf.memoria_kib.to_le_bytes());
    cabecalho.extend_from_slice(&kdf.passadas.to_le_bytes());
    cabecalho.push(kdf.paralelismo);
    cabecalho.extend_from_slice(sal);
    cabecalho.extend_from_slice(&nonce);
    debug_assert_eq!(cabecalho.len(), TAM_CABECALHO);

    let quadro = preencher(claro)?;
    let cifra = XChaCha20Poly1305::new(Key::from_slice(chave));
    let cifrado = cifra
        .encrypt(
            &nonce,
            Payload {
                msg: &quadro,
                aad: &cabecalho,
            },
        )
        .map_err(|_| ErroCofre::Corrompido("a cifra falhou"))?;
    let tam_cifrado = u32::try_from(cifrado.len()).map_err(|_| ErroCofre::GrandeDemais)?;

    let mut arquivo = cabecalho;
    arquivo.extend_from_slice(&tam_cifrado.to_le_bytes());
    arquivo.extend_from_slice(&cifrado);
    if arquivo.len() > MAX_ARQUIVO {
        return Err(ErroCofre::GrandeDemais);
    }
    Ok(arquivo)
}

/// Confere a estrutura do arquivo e devolve o cabeçalho e o trecho cifrado.
pub fn ler_cabecalho(bytes: &[u8]) -> Result<(Cabecalho, &[u8]), ErroCofre> {
    if bytes.len() > MAX_ARQUIVO {
        return Err(ErroCofre::Corrompido("arquivo grande demais"));
    }
    if bytes.len() < INICIO_CIFRADO + TAM_ETIQUETA {
        return Err(ErroCofre::Corrompido("arquivo curto demais"));
    }
    if &bytes[0..4] != MAGIC {
        return Err(ErroCofre::Corrompido("não é um cofre do Clippit"));
    }
    if bytes[4] != VERSAO {
        return Err(ErroCofre::VersaoNaoSuportada(bytes[4]));
    }
    if bytes[5] != KDF_ARGON2ID {
        return Err(ErroCofre::Corrompido("derivação de chave desconhecida"));
    }
    let u32_em =
        |i: usize| u32::from_le_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]);
    let kdf = ParamsKdf {
        memoria_kib: u32_em(6),
        passadas: u32_em(10),
        paralelismo: bytes[14],
    };
    if !kdf.dentro_dos_limites() {
        return Err(ErroCofre::Corrompido(
            "parâmetros de derivação fora dos limites",
        ));
    }
    let mut sal = [0u8; TAM_SAL];
    sal.copy_from_slice(&bytes[15..15 + TAM_SAL]);
    let mut nonce = [0u8; TAM_NONCE];
    nonce.copy_from_slice(&bytes[15 + TAM_SAL..TAM_CABECALHO]);

    let tam_cifrado = u32_em(TAM_CABECALHO) as usize;
    if bytes.len() - INICIO_CIFRADO != tam_cifrado {
        return Err(ErroCofre::Corrompido("tamanho do cifrado não confere"));
    }
    Ok((Cabecalho { kdf, sal, nonce }, &bytes[INICIO_CIFRADO..]))
}

/// Decifra o arquivo com a chave e devolve o conteúdo (sem o preenchimento).
/// Falha de autenticação = senha errada OU arquivo adulterado (não dá para distinguir, de propósito).
pub fn abrir_com_chave(
    bytes: &[u8],
    chave: &[u8; TAM_CHAVE],
) -> Result<Zeroizing<Vec<u8>>, ErroCofre> {
    let (cab, cifrado) = ler_cabecalho(bytes)?;
    let cifra = XChaCha20Poly1305::new(Key::from_slice(chave));
    let quadro = Zeroizing::new(
        cifra
            .decrypt(
                XNonce::from_slice(&cab.nonce),
                Payload {
                    msg: cifrado,
                    aad: &bytes[..TAM_CABECALHO],
                },
            )
            .map_err(|_| ErroCofre::SenhaIncorreta)?,
    );
    if quadro.len() < 4 {
        return Err(ErroCofre::Corrompido("conteúdo curto demais"));
    }
    let tam = u32::from_le_bytes([quadro[0], quadro[1], quadro[2], quadro[3]]) as usize;
    if 4 + tam > quadro.len() {
        return Err(ErroCofre::Corrompido("tamanho do conteúdo não confere"));
    }
    Ok(Zeroizing::new(quadro[4..4 + tam].to_vec()))
}

#[cfg(test)]
mod tests {
    use super::*;

    const KDF: ParamsKdf = ParamsKdf::SO_PARA_TESTES;

    fn chave(senha: &str, sal: &[u8; TAM_SAL]) -> Zeroizing<[u8; TAM_CHAVE]> {
        derivar_chave(senha.as_bytes(), sal, &KDF).unwrap()
    }

    #[test]
    fn ida_e_volta() {
        let sal = novo_sal();
        let k = chave("frase de teste", &sal);
        let arquivo = selar(&k, &sal, &KDF, b"{\"v\":1}").unwrap();
        let claro = abrir_com_chave(&arquivo, &k).unwrap();
        assert_eq!(claro.as_slice(), b"{\"v\":1}");
    }

    #[test]
    fn tamanho_e_multiplo_do_bloco_e_esconde_o_tamanho_real() {
        let sal = novo_sal();
        let k = chave("frase de teste", &sal);
        let curto = selar(&k, &sal, &KDF, b"a").unwrap();
        let medio = selar(&k, &sal, &KDF, &vec![b'a'; 3000]).unwrap();
        // Mesmo tamanho para conteúdos diferentes dentro do mesmo bloco.
        assert_eq!(curto.len(), medio.len());
        assert_eq!(curto.len(), INICIO_CIFRADO + BLOCO + TAM_ETIQUETA);
        let grande = selar(&k, &sal, &KDF, &vec![b'a'; 5000]).unwrap();
        assert_eq!(grande.len(), INICIO_CIFRADO + 2 * BLOCO + TAM_ETIQUETA);
    }

    #[test]
    fn nonce_novo_a_cada_gravacao() {
        let sal = novo_sal();
        let k = chave("frase de teste", &sal);
        let a = selar(&k, &sal, &KDF, b"igual").unwrap();
        let b = selar(&k, &sal, &KDF, b"igual").unwrap();
        assert_ne!(a[31..55], b[31..55], "o nonce se repetiu");
        assert_ne!(a[INICIO_CIFRADO..], b[INICIO_CIFRADO..]);
    }

    #[test]
    fn senha_errada_nao_abre() {
        let sal = novo_sal();
        let k = chave("frase certa 1", &sal);
        let arquivo = selar(&k, &sal, &KDF, b"segredo").unwrap();
        let errada = chave("frase errada 2", &sal);
        assert!(matches!(
            abrir_com_chave(&arquivo, &errada),
            Err(ErroCofre::SenhaIncorreta)
        ));
    }

    #[test]
    fn qualquer_bit_alterado_e_rejeitado() {
        let sal = novo_sal();
        let k = chave("frase de teste", &sal);
        let arquivo = selar(&k, &sal, &KDF, b"segredo importante").unwrap();
        // Em todo o arquivo, um bit trocado por vez nunca pode abrir "com sucesso".
        // Percorre o cabeçalho inteiro e uma amostra do cifrado (o arquivo tem ~4 KiB).
        let mut posicoes: Vec<usize> = (0..INICIO_CIFRADO + 8).collect();
        posicoes.extend((INICIO_CIFRADO..arquivo.len()).step_by(97));
        posicoes.push(arquivo.len() - 1);
        for pos in posicoes {
            let mut adulterado = arquivo.clone();
            adulterado[pos] ^= 0x01;
            let r = abrir_com_chave(&adulterado, &k);
            assert!(r.is_err(), "bit {pos} alterado e o cofre abriu");
        }
    }

    #[test]
    fn parametros_do_kdf_fazem_parte_da_autenticacao() {
        let sal = novo_sal();
        let k = chave("frase de teste", &sal);
        let mut arquivo = selar(&k, &sal, &KDF, b"x").unwrap();
        // Baixa as passadas de 1 para 2: o cabeçalho muda e a autenticação precisa falhar.
        arquivo[10] = 2;
        assert!(abrir_com_chave(&arquivo, &k).is_err());
    }

    #[test]
    fn arquivo_truncado_ou_com_lixo_no_fim_e_rejeitado() {
        let sal = novo_sal();
        let k = chave("frase de teste", &sal);
        let arquivo = selar(&k, &sal, &KDF, b"x").unwrap();
        assert!(matches!(
            ler_cabecalho(&arquivo[..arquivo.len() - 1]),
            Err(ErroCofre::Corrompido(_))
        ));
        let mut com_lixo = arquivo.clone();
        com_lixo.push(0);
        assert!(matches!(
            ler_cabecalho(&com_lixo),
            Err(ErroCofre::Corrompido(_))
        ));
        assert!(matches!(
            ler_cabecalho(b"CLPV"),
            Err(ErroCofre::Corrompido(_))
        ));
        assert!(matches!(ler_cabecalho(b""), Err(ErroCofre::Corrompido(_))));
    }

    #[test]
    fn assinatura_e_versao_sao_conferidas() {
        let sal = novo_sal();
        let k = chave("frase de teste", &sal);
        let mut arquivo = selar(&k, &sal, &KDF, b"x").unwrap();
        arquivo[0] = b'X';
        assert!(matches!(
            ler_cabecalho(&arquivo),
            Err(ErroCofre::Corrompido(_))
        ));
        arquivo[0] = b'C';
        arquivo[4] = 9;
        assert!(matches!(
            ler_cabecalho(&arquivo),
            Err(ErroCofre::VersaoNaoSuportada(9))
        ));
    }

    #[test]
    fn parametros_absurdos_sao_recusados_sem_gastar_memoria() {
        let sal = novo_sal();
        let k = chave("frase de teste", &sal);
        let mut arquivo = selar(&k, &sal, &KDF, b"x").unwrap();
        // memória = 0xFFFFFFFF KiB
        arquivo[6..10].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            ler_cabecalho(&arquivo),
            Err(ErroCofre::Corrompido(_))
        ));
        // passadas = 0xFFFFFFFF
        let mut arquivo = selar(&k, &sal, &KDF, b"x").unwrap();
        arquivo[10..14].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            ler_cabecalho(&arquivo),
            Err(ErroCofre::Corrompido(_))
        ));
    }

    #[test]
    fn tetos_do_cabecalho_nao_deixam_pedir_mais_que_o_necessario() {
        let sal = novo_sal();
        let k = chave("frase de teste", &sal);
        let com = |memoria: u32, passadas: u32, paralelismo: u8| {
            let mut arquivo = selar(&k, &sal, &KDF, b"x").unwrap();
            arquivo[6..10].copy_from_slice(&memoria.to_le_bytes());
            arquivo[10..14].copy_from_slice(&passadas.to_le_bytes());
            arquivo[14] = paralelismo;
            ler_cabecalho(&arquivo).map(|_| ())
        };

        // Os tetos em si ainda valem (só se lê o cabeçalho: nenhuma derivação roda aqui).
        assert!(com(MAX_MEMORIA_KIB, MAX_PASSADAS, MAX_PARALELISMO).is_ok());
        // Um passo acima de cada teto é recusado. Antes dos tetos novos o arquivo podia pedir 1 GiB, 32 passadas
        // e 16 faixas, e cada tentativa de senha pagava por isso.
        for (memoria, passadas, paralelismo) in [
            (MAX_MEMORIA_KIB + 1, 1, 1),
            (1024 * 1024, 3, 1),
            (64 * 1024, MAX_PASSADAS + 1, 1),
            (64 * 1024, 32, 1),
            (64 * 1024, 3, MAX_PARALELISMO + 1),
            (64 * 1024, 3, 16),
        ] {
            assert!(
                matches!(
                    com(memoria, passadas, paralelismo),
                    Err(ErroCofre::Corrompido(_))
                ),
                "{memoria} KiB, {passadas} passadas, {paralelismo} faixas devia ser recusado"
            );
        }
    }

    #[test]
    fn o_padrao_de_producao_cabe_nos_tetos_e_nao_foi_enfraquecido() {
        let padrao = ParamsKdf::PADRAO;
        assert!(padrao.dentro_dos_limites());
        // Quem baixar estes números sem querer deixa o cofre de todo mundo mais barato de quebrar offline.
        assert!(padrao.memoria_kib >= 64 * 1024, "{padrao:?}");
        assert!(padrao.passadas >= 3, "{padrao:?}");
        // E o parâmetro dos testes nunca pode ser confundido com ele.
        assert_ne!(padrao, ParamsKdf::SO_PARA_TESTES);
    }

    #[test]
    fn derivacao_e_deterministica_e_depende_do_sal_e_da_senha() {
        let sal = novo_sal();
        let a = chave("mesma senha", &sal);
        let b = chave("mesma senha", &sal);
        assert_eq!(*a, *b);
        let c = chave("outra senha!", &sal);
        assert_ne!(*a, *c);
        let sal2 = novo_sal();
        let d = chave("mesma senha", &sal2);
        assert_ne!(*a, *d);
    }

    /// Vetor fixo: se alguém trocar a derivação ou o formato sem querer, os cofres que já existem deixam de abrir.
    ///
    /// O valor esperado vem de outra implementação (libsodium, via PyNaCl:
    /// `argon2id.kdf(32, b"senha-do-vetor", bytes([7])*16, opslimit=1, memlimit=64*1024)`), não desta crate.
    #[test]
    fn vetor_fixo_da_derivacao() {
        let sal = [7u8; TAM_SAL];
        let k = derivar_chave(b"senha-do-vetor", &sal, &KDF).unwrap();
        let hex: String = k.iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(
            hex, "15bac7f8e573c2a74abb3b8ecc337b268e87bea18c6863af277e37ac729e5b79",
            "chave derivada mudou: o formato/derivação do cofre não pode mudar sem migração"
        );
    }
}
