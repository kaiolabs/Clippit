"""Instruções das ações de texto, compartilhadas pelas interfaces Linux e macOS."""

TRANSFORMS = {
    "resumir": "Resuma o texto em português do Brasil, em poucos tópicos curtos. Só o resumo.",
    "traduzir": "Traduza o texto. Se estiver em português, para inglês; se estiver em outra língua, para "
                "português do Brasil. Responda só com a tradução, mantendo o formato.",
    "explicar": "Explique o texto de forma simples e curta, em português do Brasil.",
    "formal": "Reescreva o texto mais formal e profissional, mesmo idioma, mesmo sentido. Só o texto novo.",
    "casual": "Reescreva o texto mais leve e casual, mesmo idioma, mesmo sentido. Só o texto novo.",
    "curto": "Reescreva o texto mais curto e direto, mesmo idioma. Só o texto novo.",
    "responder": "Escreva uma resposta curta, educada e natural a esta mensagem, em nome do usuário, no mesmo "
                 "idioma da mensagem. Só a resposta.",
}
