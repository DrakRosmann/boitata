# Arquitetura

```
 navegador ou app ──WebSocket 8775──▶ boitata-bridge ──rádio serial, UDP ou TCP──▶ veículo
                                          │      └────────────────────────────────▶ caixa de ignição
                                          └──TCP──▶ rotctld (rotor de antena)
```

| Pasta | O que é |
|---|---|
| `onboard/core` | protocolo, assinatura, estimador, lógica de voo, lógica da caixa e contas dos sensores. Rust `no_std` |
| `onboard/firmware` | o núcleo na placa Aracuã-7 (STM32H743) |
| `bridge` | ponte: rádio, contagem, planejador, órbita, gravação, diário. Também o veículo simulado |
| `gcs-web` | interface (React, MapLibre) |
| `desktop` | app Tauri com tudo junto |
| `tests` | cenários de ponta a ponta com a ponte e o veículo simulado de verdade |

## Um núcleo, três lugares

`onboard/core` roda no computador de bordo, no veículo simulado e na ponte. O que o simulador testa é a
mesma lógica que voa, e os dois lados do rádio usam a mesma definição das mensagens.

A cada 10 ms, `FlightComputer::step` recebe as medidas e devolve as saídas (paraquedas, apito). Ele não conhece
pino nem relógio: o tempo entra junto com as medidas.

**Estimador.** Filtro de altitude e velocidade com barômetro e acelerômetro, mais a atitude pelo giroscópio. No
chão ele acompanha a pressão para não confundir a mudança do tempo com subida. Perto do som o barômetro erra por
causa da onda de choque: acima de `MACH_LOCK` vale só a inércia, e o apogeu não é declarado.

**Fases.** Decolagem por aceleração mantida ou por altura com velocidade, e só com o veículo armado. Apogeu
quando a velocidade passa a ser de descida ou quando já caiu 5 m do máximo. `APOGEE_TMR` é a reserva por tempo.

## Contagem

A contagem mora na ponte: fechar a janela não a perde. Sem nenhuma interface ligada ela segura. Cada
critério começa a valer num instante (por exemplo, a votação a partir de T−1 min) e, dali em diante, se
falhar por um momento, segura a contagem. Uma espera nos últimos 10 s desarma a caixa e recomeça de T−30 s.
Se o foguete não decola depois da ignição, a tela pede 60 s antes de alguém se aproximar.

A ponte manda armar e acender, mas quem permite é a caixa (veja [protocolo.md](protocolo.md)).

## Previsão

O planejador integra o voo em três graus de liberdade, com atmosfera padrão, arrasto que varia com o
Mach, curva de empuxo do motor e vento por camadas. A dispersão repete o voo variando vento, empuxo, arrasto e
inclinação da rampa. Em voo, o pouso é recalculado com a descida medida e o vento que o próprio veículo
mediu na subida.

É um modelo de ponto: não calcula centro de pressão, margem estática nem esforços na estrutura.

A órbita usa SGP4, com elementos do CelesTrak, colados à mão ou calculados pelo GPS de bordo.

## Segurança da ponte

Escuta só em `127.0.0.1`. Aberta na rede (`--ws 0.0.0.0:8775`), exige token; sem `--token`, gera um e mostra no
log. A frase secreta fica em `estacao.json` e não é mandada à interface.

Saem da máquina só três pedidos: imagens do mapa (Esri), vento previsto (Open-Meteo, com a posição
arredondada a três casas) e elementos orbitais (CelesTrak). Os dois últimos só quando alguém clica.
