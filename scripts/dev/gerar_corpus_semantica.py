#!/usr/bin/env -S python3 -I
"""Gera scripts/tests/dados/semantica_avaliacao.json (só desenvolvimento; rode uma vez ao editar o corpus)."""

from __future__ import annotations

import json
from pathlib import Path

RAIZ = Path(__file__).resolve().parents[1]
SAIDA = RAIZ / "tests" / "dados" / "semantica_avaliacao.json"


def _itens() -> list[dict]:
    """>=150 entradas realistas de área de transferência, PT/EN, sem literais de credencial."""
    blocos: list[tuple[str, list[str]]] = [
        (
            "comida",
            [
                "Receita de bolo de cenoura com cobertura de chocolate — forno 180°C, 40 min",
                "Lista de compras: arroz, feijão, cebola, tomate, frango, leite, café",
                "Ingredientes: 3 ovos, 2 xícaras de farinha, 1 xícara de açúcar, 200 ml de óleo",
                "Restaurante japonês na Rua das Flores — pedir combinado salmão",
                "Substituir manteiga por azeite na receita de quinoa",
                "Meal prep domingo: frango grelhado, batata doce e brócolis",
                "How to make sourdough bread: feed starter 12h before baking",
                "Pizza night — capricciosa, sem azeitona",
                "Calorias aproximadas: salada Caesar 320 kcal",
                "Marcar reserva jantar aniversário sábado 20h",
                "Receita vegan de strogonoff de cogumelos",
                "Temperos: páprica defumada, cominho, orégano",
                "Batch cook: sopa de legumes congela bem 3 meses",
            ],
        ),
        (
            "saude",
            [
                "Consulta cardiologista dia 15 às 14h — levar exames de sangue",
                "Lembrete: tomar vitamina D após o café",
                "Dentista confirmou limpeza semana que vem terça 9h",
                "Sintomas: dor leve no joelho direito ao subir escada",
                "Plano de treino: 3x musculação, 2x caminhada 5 km",
                "Blood pressure log: 120/80 morning average",
                "Physio appointment — bring insurance card and referral",
                "Sleep hygiene: no screens after 22h",
                "Alergia a amendoim — checar rótulo de barras de cereal",
                "Medicação: 1 comprimido à noite com água",
                "Telemedicine link for follow-up dermatology",
                "Vacina influenza posto de saúde zona sul sábado",
            ],
        ),
        (
            "financas",
            [
                "Pagar conta de luz vencimento 12/10 — código de barras no app do banco",
                "Orçamento mensal: aluguel 35%, mercado 20%, lazer 10%",
                "Investir parcela fixa em fundo conservador todo dia 5",
                "Invoice #4821 — net 30, send PDF to accounting",
                "Expense report: hotel 3 nights, meals, taxi airport",
                "Meta: reserva emergência 6 meses de despesas",
                "Comparar taxas cartão vs PIX para fornecedor",
                "Imposto de renda: guardar recibos de consultas e mensalidade escolar",
                "Budget Q4 — reduce SaaS subscriptions audit",
                "Boleto condomínio referência apartamento 302",
                "Câmbio USD/BRL cotação para viagem",
                "Renegociar plano de internet — concorrente oferece 500 Mbps",
            ],
        ),
        (
            "trabalho",
            [
                "Pauta reunião sprint: backlog, impedimentos, demo sexta",
                "Follow up with client about timeline for phase 2",
                "Action items: Kaio — draft spec; Maria — wireframes",
                "Stand-up notes: blocked on API credentials from partner",
                "Slide deck title: Q3 results and roadmap",
                "Contrato freelancer — revisar cláusula de confidencialidade",
                "1:1 manager: career growth and mentorship",
                "Post-mortem incident: root cause DNS misconfiguration",
                "OKRs team: reduce deploy time, improve NPS support",
                "Convite calendário: Workshop design system quarta 15h",
                "Out of office auto-reply draft for vacation week",
                "Hiring: screen CVs for backend Python role",
            ],
        ),
        (
            "codigo",
            [
                "SELECT users.id, users.name FROM users JOIN orders ON orders.user_id = users.id WHERE orders.total > 100",
                "git commit -m \"fix: handle empty clipboard in daemon\"",
                "def normalize_word(w: str) -> str: return unicodedata.normalize('NFD', w.lower())",
                "docker compose up -d postgres redis",
                "npm run build && npm run test -- --watch=false",
                "Rust: cargo test -p clippit-core --features default",
                "pytest -xvs tests/test_api.py::test_login",
                "kubectl get pods -n staging",
                "CSS: border-radius 6px; backdrop-filter blur(12px);",
                "TypeError: cannot read property 'map' of undefined at line 42",
                "RFC: use event sourcing for audit trail",
                "Shell: find . -name '*.pyc' -delete",
            ],
        ),
        (
            "viagem",
            [
                "Passagem GRU → LIS 14/03 voo noturno — check-in 24h antes",
                "Endereço hotel: Av. da Liberdade 123, Lisboa, 1250-096",
                "Itinerário: dia 1 Alfama, dia 2 Sintra, dia 3 Cascais",
                "Travel insurance policy number TR-998877",
                "Packing list: adapter EU, sunscreen, walking shoes",
                "Uber estimate airport to downtown 45 BRL",
                "Passport renewal appointment consulate Thursday",
                "Airbnb check-in code will arrive at 15:00",
                "Map link: trail Pico do Jaraguá viewpoint",
                "Visa requirements for Schengen — bank statement 3 months",
                "Rail Eurail pass activation at Lisbon Oriente",
                "Ferry schedule Ilha Grande Friday morning",
            ],
        ),
        (
            "compras",
            [
                "Carrinho e-commerce: monitor 27\", teclado mecânico, hub USB-C",
                "Cupom frete grátis válido até domingo",
                "Comparar preço notebook mesmo modelo em 3 lojas",
                "Order #ZX-4412 shipped via carrier — track link",
                "Return policy 30 days unworn tags attached",
                "Wishlist presente casamento — lista no site",
                "Black Friday alert: SSD 2TB target price 450",
                "Marketplace seller rating 4.8 — read negative reviews",
                "Assinatura café entrega mensal cancelar antes do dia 25",
                "Peças reposição torneira modelo XYZ compatível",
                "Garage sale Saturday 8am — tools and books",
                "Gift card balance check customer service",
            ],
        ),
        (
            "mensagens",
            [
                "Oi mãe, chego umas 19h, pode jantar sem esperar",
                "Thanks for sending the docs — I'll review tonight",
                "Confirmado churrasco domingo na casa do João",
                "Parabéns pelo novo emprego! Muito feliz por você",
                "Sorry running 10 min late to the call",
                "Você viu o episódio novo da série? Sem spoilers",
                "Happy birthday! Hope you have a great day",
                "Resposta automática: estou em viagem com acesso limitado ao e-mail",
                "Grupo família: foto da formatura ficou ótima",
                "Can we reschedule to Thursday same time?",
                "Obrigada pela ajuda ontem no projeto",
                "Mensagem apagada",
            ],
        ),
        (
            "estudo",
            [
                "Resumo capítulo 4: regressão linear e regularização L2",
                "Flashcards inglês: albeit, notwithstanding, hence",
                "Assignment due Sunday 23:59 — submit PDF on portal",
                "MOOC week 3 quiz: neural networks backprop",
                "Bibliography APA format for journal article",
                "Study group Saturday library room 2B calculus",
                "Notas aula: teorema de Bayes e exemplos práticos",
                "Coursera certificate download link available",
                "Thesis outline chapter 1 introduction motivation",
                "Language exchange partner prefers Tuesday evenings",
                "Pomodoro 25 min — chapter on distributed systems",
                "Exam permitted formula sheet one page both sides",
            ],
        ),
        (
            "casa",
            [
                "Encanador agendado quinta 10h — vazamento pia cozinha",
                "Lista manutenção: trocar filtro ar condicionado, testar alarme",
                "Manual eletrodoméstico lavadora — código erro E4 drenagem",
                "Paint color swatch: Sage Green 2133-50 living room",
                "IKEA assembly: missing screw pack contact support",
                "Regar plantas segunda e quinta — suculentas menos água",
                "Lease renewal offer 3% increase negotiate",
                "Smart bulb pairing reset sequence 3x on-off",
                "Recycling pickup moved to Wednesday city notice",
                "Measure window for blackout curtains 140x220 cm",
                "Gutter cleaning before rainy season",
                "Contractor quote roof inspection after storm",
            ],
        ),
        (
            "midia",
            [
                "Playlist Spotify foco instrumental — link compartilhado",
                "Crítica filme: fotografia excelente, ritmo lento",
                "Podcast episódio sobre história do Linux recommend",
                "Steam sale wishlist cyberpunk RPG 40% off",
                "Book club next title: sci-fi translated from Chinese",
                "YouTube tutorial thumbnail design tips",
                "Concert tickets on sale Friday 10am — set reminder",
                "Netflix profile kids PIN changed",
                "Subtítulos PT-BR sincronizar delay -200ms",
                "Photography EXIF: f/2.8 1/200 ISO 400",
                "Fanfic chapter upload schedule Tuesdays",
                "Board game night invite — bring Catan expansions",
            ],
        ),
        (
            "ruido",
            [
                "contato@exemplo.com.br",
                "Texto simples de teste",
                '{"status": "ok", "code": 0}',
                "ok",
                "obrigado",
                "thanks",
                "12345678901",
                "https://example.com",
                "-----",
                "...",
                "lorem ipsum",
                "asdf",
                "NULL",
                "todo",
                "draft",
                "xxx",
                "11111",
                "test@test.local",
                '{"a":1}',
                "👍",
                "sim",
                "não",
                "yes",
                "no",
                "ping",
                "done",
                "copy",
                "paste",
                "clip",
                "tmp",
            ],
        ),
        (
            "extras_pt_en",
            [
                "Agenda: alinhar cronograma de entrega com stakeholders",
                "Kubernetes ingress TLS certificate renewal",
                "Receita médica: repouso 48h e hidratação",
                "Wire transfer SWIFT details requested by supplier",
                "Tabela nutricional: fibras 8g, proteínas 12g por porção",
                "Meeting note: decided to postpone launch one week",
                "Endereço entrega: Rua Beta 456, Bloco C apt 1201",
                "chmod +x deploy.sh && ./deploy.sh staging",
                "Lista convidados festa junina — confirmar até sexta",
                "Documentação API paginação cursor-based",
                "Heart rate zone 2 training 45 minutes",
                "Orçamento reforma banheiro: azulejo, box, louças",
                "Snippet CSS flex center vertically and horizontally",
                "Reminder water plants before trip",
                "Código PIX aleatório só para exemplo de formato",
            ],
        ),
    ]
    itens: list[dict] = []
    n = 1
    for assunto, textos in blocos:
        for t in textos:
            itens.append({"id": n, "assunto": assunto, "texto": t})
            n += 1
    return itens


def _consultas(itens: list[dict]) -> tuple[list[dict], list[str]]:
    por_assunto: dict[str, list[int]] = {}
    for it in itens:
        por_assunto.setdefault(it["assunto"], []).append(it["id"])

    conceituais = [
        ("comida e cozinha", {"comida"}, 0),
        ("marcar consulta médica", {"saude"}, 0),
        ("finanças pessoais", {"financas"}, 0),
        ("reunião de equipe", {"trabalho"}, 0),
        ("programação e banco de dados", {"codigo"}, 0),
        ("viagem internacional", {"viagem"}, 0),
        ("comprar online", {"compras"}, 0),
        ("mensagem para família", {"mensagens"}, 0),
        ("estudar para prova", {"estudo"}, 0),
        ("consertar coisas em casa", {"casa"}, 0),
        ("filme série música", {"midia"}, 0),
        ("receita doce", {"comida"}, 0),
        ("health and wellness", {"saude"}, 0),
        ("money and invoices", {"financas"}, 0),
        ("sprint planning", {"trabalho"}, 0),
        ("sql query", {"codigo"}, 0),
        ("hotel address", {"viagem"}, 0),
        ("e-commerce order", {"compras"}, 0),
        ("birthday wishes", {"mensagens"}, 0),
        ("machine learning course", {"estudo"}, 0),
        ("home repair plumber", {"casa"}, 0),
        ("podcast recommendation", {"midia"}, 0),
        ("lista supermercado", {"comida"}, 0),
        ("dentista", {"saude"}, 0),
        ("pagar boleto", {"financas"}, 0),
        ("cliente projeto prazo", {"trabalho"}, 0),
        ("docker containers", {"codigo"}, 0),
        ("passagem aérea", {"viagem"}, 0),
        ("devolução produto", {"compras"}, 0),
        ("atrasado na call", {"mensagens"}, 0),
        ("tese universidade", {"estudo"}, 0),
        ("pintar parede", {"casa"}, 0),
        ("ingresso show", {"midia"}, 0),
        ("bolo cenoura", {"comida"}, 0),
        ("exame sangue", {"saude"}, 0),
        ("relatório despesas", {"financas"}, 0),
        ("design system", {"trabalho"}, 0),
        ("erro javascript", {"codigo"}, 0),
        ("passaporte visto", {"viagem"}, 0),
        ("frete grátis", {"compras"}, 0),
        ("happy birthday message", {"mensagens"}, 0),
        ("distributed systems", {"estudo"}, 0),
        ("ar condicionado filtro", {"casa"}, 0),
        ("steam jogos", {"midia"}, 0),
        ("meal prep healthy", {"comida"}, 0),
        ("fisioterapia", {"saude"}, 0),
        ("orçamento trimestral", {"financas"}, 0),
    ]
    consultas: list[dict] = []
    for texto, assuntos, _ in conceituais:
        rel: set[int] = set()
        for a in assuntos:
            rel.update(por_assunto.get(a, [])[:3])
        consultas.append({"texto": texto, "relevantes": sorted(rel)})

    sem_relevante = [
        "astronomia exoplanetas",
        "receita de perfume artesanal",
        "como treinar papagaio",
        "tabela periódica terras raras",
        "curso de escultura em gelo",
        "protocolo zigbee mesh",
        "história império bizantino",
        "manutenção helicóptero",
    ]
    return consultas, sem_relevante


def main() -> None:
    itens = _itens()
    consultas, vazias = _consultas(itens)
    dados = {
        "versao": 1,
        "itens": itens,
        "consultas": consultas,
        "consultas_sem_relevante": vazias,
        "tamanhos_acervo": [20, 50, len(itens)],
    }
    SAIDA.parent.mkdir(parents=True, exist_ok=True)
    SAIDA.write_text(json.dumps(dados, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")
    print(f"Gravado {SAIDA}: {len(itens)} itens, {len(consultas)} consultas, {len(vazias)} vazias")


if __name__ == "__main__":
    main()