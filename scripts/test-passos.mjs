// Testa o trecho "passos" do core.js (nomes e ícones das ferramentas que a IA usa, e o tempo legível).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const aqui = dirname(fileURLToPath(import.meta.url));
const fonte = readFileSync(join(aqui, '..', 'gnome-extension', 'clippit-corretor@clippit', 'core.js'), 'utf8');
const bloco = fonte.split('// @passos:begin')[1]?.split('// @passos:end')[0];
assert.ok(bloco, 'trecho @passos não encontrado no core.js');
const { passoAmigavel, tempoLegivel, PASSO_FERRAMENTA } = new Function(`${bloco}\nreturn {passoAmigavel, tempoLegivel, PASSO_FERRAMENTA};`)();

// Ferramenta do Clippit vira frase; o nome técnico some do detalhe.
assert.deepEqual(passoAmigavel({ferramenta: 'mcp', titulo: 'Usando clippit', detalhe: 'espaco_em_disco'}),
    {icone: 'folder', titulo: 'Medindo o espaço em disco', detalhe: ''});
// MCP desconhecido, comando e arquivo ficam com o que o programa deu, com o ícone do tipo.
assert.deepEqual(passoAmigavel({ferramenta: 'mcp', titulo: 'Usando outro', detalhe: 'coisa_nova'}),
    {icone: 'sparkles', titulo: 'Usando outro', detalhe: 'coisa_nova'});
assert.deepEqual(passoAmigavel({ferramenta: 'comando', titulo: 'Rodando comando', detalhe: 'ls -la'}),
    {icone: 'terminal', titulo: 'Rodando comando', detalhe: 'ls -la'});
assert.equal(passoAmigavel({ferramenta: 'web', titulo: 'Pesquisando na web', detalhe: 'x'}).icone, 'globe');
assert.equal(passoAmigavel({ferramenta: 'info', titulo: 'Usou x', resumo: 'Ferramenta liberada.'}).detalhe, 'Ferramenta liberada.');
assert.equal(passoAmigavel({}).icone, 'sparkles', 'sem tipo: ícone padrão');
assert.equal(passoAmigavel({ferramenta: 'imagem', titulo: 'Gerando imagem'}).icone, 'image');
assert.equal(passoAmigavel({ferramenta: 'espera', titulo: 'Aguardando'}).icone, 'clock');

// Toda ferramenta do servidor com nome amigável tem ícone e frase.
for (const [nome, [icone, frase]] of Object.entries(PASSO_FERRAMENTA)) {
    assert.ok(icone && frase, nome);
}

// Tempo.
assert.equal(tempoLegivel(3.24), '3,2 s');
assert.equal(tempoLegivel(0), '0,0 s');
assert.equal(tempoLegivel(65), '1 min 05 s');
assert.equal(tempoLegivel(-4), '0,0 s');

console.log('passos do chat (extensão): ok');
