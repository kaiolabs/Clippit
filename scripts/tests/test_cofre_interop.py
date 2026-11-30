"""O arquivo do cofre gravado pelo Rust abre com OUTRA implementação (libsodium, via PyNaCl).

`crates/clippit-core/tests/fixtures/cofre-v1.bin` é gravado pelo código do cofre (Argon2id + XChaCha20-Poly1305,
cabeçalho de 55 bytes como dado autenticado, conteúdo preenchido até múltiplos de 4 KiB) e o mesmo arquivo é aberto
por um teste do Rust (`abre_o_arquivo_de_referencia_v1`). Aqui ele é aberto sem usar uma linha do código do Clippit:
se o formato mudasse sem querer (ou o Rust e a documentação discordassem), este teste quebra.

Sem PyNaCl o teste é pulado (no CI ele é instalado: apt `python3-nacl`).
"""

import json
import struct
import unittest
from pathlib import Path

try:
    from nacl import bindings, exceptions, pwhash
except ImportError:  # pragma: no cover - só sem PyNaCl
    bindings = exceptions = pwhash = None

ARQUIVO = Path(__file__).resolve().parents[2] / "crates" / "clippit-core" / "tests" / "fixtures" / "cofre-v1.bin"
SENHA = "interop-senha-1"
TAM_CABECALHO = 55


def abrir(bruto: bytes, senha: str) -> dict:
    """Decifra seguindo só o formato documentado em crates/clippit-core/src/vault/formato.rs."""
    assert bruto[:4] == b"CLPV", "assinatura"
    versao, kdf = bruto[4], bruto[5]
    assert (versao, kdf) == (1, 1), "versão 1, Argon2id"
    memoria_kib, passadas = struct.unpack_from("<II", bruto, 6)
    paralelismo = bruto[14]
    assert paralelismo == 1, "libsodium só faz Argon2id com 1 faixa"
    sal, nonce = bruto[15:31], bruto[31:55]
    (tamanho,) = struct.unpack_from("<I", bruto, TAM_CABECALHO)
    cifrado = bruto[TAM_CABECALHO + 4 :]
    assert len(cifrado) == tamanho, "tamanho do cifrado confere"
    chave = pwhash.argon2id.kdf(32, senha.encode(), sal, opslimit=passadas, memlimit=memoria_kib * 1024)
    quadro = bindings.crypto_aead_xchacha20poly1305_ietf_decrypt(cifrado, bruto[:TAM_CABECALHO], nonce, chave)
    assert len(quadro) % 4096 == 0, "preenchido até múltiplos de 4 KiB"
    (n,) = struct.unpack_from("<I", quadro, 0)
    assert not any(quadro[4 + n :]), "o preenchimento é de zeros"
    return json.loads(quadro[4 : 4 + n])


@unittest.skipIf(pwhash is None, "PyNaCl não instalado")
class CofreInteropTest(unittest.TestCase):
    def setUp(self):
        self.bruto = ARQUIVO.read_bytes()

    def test_libsodium_abre_o_arquivo_gravado_pelo_rust(self):
        dados = abrir(self.bruto, SENHA)
        self.assertEqual(dados["v"], 1)
        por_rotulo = {i["rotulo"]: i for i in dados["itens"]}
        self.assertEqual(set(por_rotulo), {"Chave de referência", "Acentuação e outros alfabetos"})
        self.assertEqual(por_rotulo["Chave de referência"]["texto"], "segredo-de-interop-001")
        self.assertEqual(por_rotulo["Chave de referência"]["origem"], "manual")
        self.assertEqual(por_rotulo["Acentuação e outros alfabetos"]["texto"], "ação-ü-日本語-002")
        self.assertEqual(por_rotulo["Acentuação e outros alfabetos"]["origem"], "historico")

    def test_tamanho_e_conteudo_em_claro(self):
        # cabeçalho (55) + campo de tamanho (4) + um bloco de 4 KiB + etiqueta Poly1305 (16)
        self.assertEqual(len(self.bruto), TAM_CABECALHO + 4 + 4096 + 16)
        for agulha in ("segredo-de-interop-001", "Chave de referência", "ação", "manual"):
            self.assertNotIn(agulha.encode(), self.bruto)

    def test_senha_errada_nao_abre(self):
        with self.assertRaises(exceptions.CryptoError):
            abrir(self.bruto, "interop-senha-2")

    def test_cabecalho_alterado_nao_abre(self):
        # O cabeçalho é dado autenticado: trocar até um bit do nonce, do sal ou dos parâmetros faz a abertura falhar.
        for posicao in (4, 6, 10, 14, 15, 31, 54):
            adulterado = bytearray(self.bruto)
            adulterado[posicao] ^= 0x01
            with self.subTest(posicao=posicao), self.assertRaises((exceptions.CryptoError, AssertionError, ValueError)):
                abrir(bytes(adulterado), SENHA)

    def test_o_cabecalho_inteiro_e_dado_autenticado(self):
        # Mesma chave, mesmo nonce, mesmo cifrado; só o cabeçalho (aqui o byte da versão e o do KDF, que não entram
        # na derivação da chave) muda: a etiqueta Poly1305 não confere. Prova que os 55 bytes são o AAD.
        memoria_kib, passadas = struct.unpack_from("<II", self.bruto, 6)
        chave = pwhash.argon2id.kdf(
            32, SENHA.encode(), self.bruto[15:31], opslimit=passadas, memlimit=memoria_kib * 1024
        )
        nonce, cifrado = self.bruto[31:55], self.bruto[TAM_CABECALHO + 4 :]
        original = self.bruto[:TAM_CABECALHO]
        bindings.crypto_aead_xchacha20poly1305_ietf_decrypt(cifrado, original, nonce, chave)  # com o AAD certo abre
        for posicao in (4, 5):
            aad = bytearray(original)
            aad[posicao] ^= 0x01
            with self.subTest(posicao=posicao), self.assertRaises(exceptions.CryptoError):
                bindings.crypto_aead_xchacha20poly1305_ietf_decrypt(cifrado, bytes(aad), nonce, chave)

    def test_cifrado_alterado_nao_abre(self):
        adulterado = bytearray(self.bruto)
        adulterado[-1] ^= 0x01
        with self.assertRaises(exceptions.CryptoError):
            abrir(bytes(adulterado), SENHA)


if __name__ == "__main__":
    unittest.main()
