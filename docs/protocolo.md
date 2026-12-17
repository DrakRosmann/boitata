# Protocolo de rádio

O que passa entre o veículo, a caixa de ignição e a estação. Serve para escrever outro firmware, outro
receptor ou um decodificador. O código de referência é `onboard/core` (`frame.rs`, `msg.rs`,
`auth.rs`), e os quadros de exemplo daqui são conferidos por um teste.

## Quadro

```
COBS( cabeçalho CCSDS 6 | carga 1..128 | CRC-16 ) 0x00
```

* **Cabeçalho** primário do pacote espacial CCSDS 133.0-B, big-endian: versão 0; tipo (0 telemetria,
  1 telecomando); bit de cabeçalho secundário sempre 1; APID de 11 bits; sequência `11` mais contador
  de 14 bits; tamanho da carga mais CRC, menos 1.
* **CRC-16/CCITT-FALSE** (polinômio 0x1021, início 0xFFFF) sobre o cabeçalho e a carga.
* **COBS** tira os zeros do quadro; o 0x00 só aparece no fim. Quem liga o rádio no meio de uma
  transmissão se acerta no zero seguinte.

O mesmo fluxo aceita frases NMEA (`GGA` e `RMC`, com soma conferida), para acompanhar um rastreador GPS
comum sem computador de bordo.

Inteiros e floats (IEEE 754) são big-endian. Quem decodifica deve aceitar bytes a mais no fim da carga:
versões novas acrescentam campos ali.

## APID

| | Veículo | Caixa de ignição |
|---|---|---|
| Telemetria | `0x100` + mensagem | `0x200` + mensagem |
| Telecomando | `0x010` | `0x020` |

O veículo simulado usa mais dois, `0x300` e `0x030`: veja [Controles do simulador](#controles-do-simulador).

## Telemetria

| Nº | Mensagem | Quando | Campos |
|---|---|---|---|
| 1 | Status | 1 Hz | `t_ms u32, class u8, state u8, stage u8, flags u16, batt_mv u16, batt_ma i16, temp_c i8, rssi i8, tc_ok u16, tc_bad u16, deploy u8, max_alt f32, max_vel f32, max_acc f32, params_crc u16, session u32, fw u8×3` |
| 2 | Nav | `NAV_HZ` (10) | `t_ms u32, lat i32 (1e-7°), lon i32, alt_msl f32, alt f32, vz f32, vn f32, ve f32, acc i16×3 (0,1 m/s²), tilt i16 (0,1°), tilt_az i16, roll_rate i16 (0,1°/s), pressure f32 (Pa), sats u8, fix u8` |
| 3 | Evento | 4 vezes cada | `t_ms u32, n u8, code u8, arg u8, alt f32, vz f32` |
| 4 | Confirmação | a cada comando | `counter u32, cmd u8, result u8, reason u8` |
| 5 | Parâmetro | a pedido | `index u8, count u8, value f32, nome (até 12 letras)` |
| 6 | Ambiente | 1 Hz | `t_ms u32, temp_c f32, humidity f32, uv f32, radiation f32, light f32` (NaN = sem sensor) |
| 7 | Nave | 1 Hz | `t_ms u32, soc u8, sunlit u8, solar_mw u16, load_mw u16, rate i16×3 (0,01°/s), point_err u16 (0,01°), wheel i16×3, stored_kb u32, sent_kb u32, panel_c i8, boots u16, antenna u8` |
| 8 | Órbita | 10 s | `epoch_ms u64, mean_motion f64, ecc f32, inc f32, raan f32, argp f32, mean_anomaly f32, bstar f32` (elementos médios TEME, para SGP4) |
| 9 | Caixa | 2 Hz | `t_ms u32, flags u16, batt_mv u16, wind f32, wind_dir u16, gust f32, temp_c f32, humidity u8, pressure f32, fired_ms u32, session u32` |
| 10 | Memória | 5 s, no chão | `total u16, used u16, active u8`, depois até 16 vezes `n u16, first u16, blocks u16` (voo, primeiro bloco e quantos; tudo em blocos de 512 bytes) |
| 11 | Trecho da gravação | a pedido | `block u16, part u8 (0 a 7), 64 bytes` |
| 12 | Trajetória | nave, 4 Hz | `epoch_ms u64, x f64, y f64, z f64, vx f64, vy f64, vz f64, thrust_n f32, prop_kg f32, mass_kg f32, stage u8, engines u8` (TEME, km e km/s; `engines`: motores acesos, 255 = não se sabe; pacotes antigos não têm esse último byte) |
| 13 | Atitude | nave, 5 Hz | `t_ms u32, mode u8, qw qx qy qz i16, gw gx gy gz i16, rate i16×3 (0,001°/s), jets u16` |
| 14 | Porto | nave perto de uma estação, 5 Hz | `t_ms u32, state u8, x y z f32 (m), vx vy vz f32 (m/s), pw px py pz i16` |
| 15 | Reentrada | cápsula na atmosfera, 5 Hz | `t_ms u32, acc f32 (m/s²), flux f32 (kW/m²), shield_c i16, mains u8, fitted u8` (principais abertos, de quantos) |
| 16 | Pouso com motor | nave descendo, 5 Hz | `t_ms u32, contact u8, h x y f32 (m), vx vy vz f32 (m/s), wx wy wz f32 (pedida), throttle u8 (%), pw px py pz i16` |

O eixo x do corpo aponta para o nariz, e o z, em pé na rampa, para o sul: sem bússola, é disso que sai o rumo
`tilt_az` (0 = norte, 90 = leste). `alt` é a altura sobre a rampa; `alt_msl`, a do GPS. As cópias de um
evento têm o mesmo `n`.

**class:** 1 foguete, 2 sonda, 3 nave, 4 lançador com uma nave em cima (depois de solta, os estados são os da nave).

**state:** 0 ligando, 1 no chão, 2 armado, 3 motor queimando, 4 subida livre, 5 depois do apogeu, 6 no piloto,
7 no principal, 8 pousado, 10 balão subindo, 11 sonda descendo, 20 estabilizando, 21 modo seguro,
22 nominal, 23 ciência, 24 descarregando dados, 25 na atmosfera, 26 nos paraquedas de freio, 27 nos principais,
28 pousada. Os quatro últimos são consequência do voo: não se pede um deles pelo comando 11.

**flags do veículo (bit):** 0 armado, 1 GPS, 2 barômetro, 3 IMU, 4 gravando, 5 bateria fraca, 6 barômetro
ignorado (transônico), 7 apitando, 8 chave de fábrica, 9 carga útil ligada.

**deploy (bit):** 0 e 1 piloto e principal comandados, 2 e 3 abertura confirmada, 4 e 5 circuito pronto.

**flags da caixa (bit):** 0 chave física, 1 armada, 2 continuidade, 3 sirene, 4 acendendo, 5 já acendeu.

**code:** 1 ligou, 2 armou, 3 desarmou, 4 decolagem, 5 fim da queima, 6 separação, 7 estágio aceso,
8 apogeu, 9 e 10 piloto comandado e confirmado, 11 e 12 principal comandado e confirmado, 13 pouso,
14 estouro do balão, 15 linha cortada, 16 mudou de modo, 17 bateria fraca, 18 temporizador de reserva,
19 abertura à mão, 20 modo seguro, 21 reiniciou em voo e continuou (`arg` = fase retomada),
22 coifa solta, 23 nave solta em órbita, 24 e 25 motor da nave aceso e apagado (`arg` = estágio),
26 acoplada, 27 solta do porto, 28 encostou fora dos limites,
29 entrou na atmosfera. Depois de um 21 a
`sessão` muda, mas `t_ms` e `n` continuam de onde estavam.

Exemplo: apogeu (evento 5, sequência 42) aos 18,25 s, com 1680,5 m e −0,25 m/s.

```
05 09 03 c0 2a 02 10 01 09 47 4a 05 08 01 44 d2 10 03 be 80 01 03 25 11 00
```

### Atitude e porto

Os quatérnios levam do corpo da nave para o TEME, com cada parte multiplicada por 32767: `q` é onde ela está, `g` o
alvo e `p` a atitude certa para entrar no porto. No corpo, x sai pelo nariz, y pela direita e z por baixo. Girar no
sentido positivo é rolar para a direita (x), subir o nariz (y) e levar o nariz para a direita (z).

No pacote do porto, x entra no porto, y vai para a direita e z para baixo. `x` é quanto falta para encostar, e `vx`
positivo é a nave chegando.

**mode:** 0 livre, 1 parada em relação às estrelas, 2 progrado, 3 retrógrado, 4 normal, 5 antinormal, 6 para cima,
7 para o chão, 8 Sol, 9 Terra, 10 próxima queima, 11 porto, 12 à mão,
13 escudo na frente, 14 pouso com motor.

**contact do pouso:** 0 voando, 1 pousada, 2 bateu.

**state do porto:** 0 livre, 1 acoplada, 2 encostou torto e voltou, 3 bateu.

**jets (bit):** dois por eixo, o sentido positivo e o negativo. De 0 a 5 giram em x, y e z; de 6 a 11 empurram em x, y e z.

## Telecomando

Carga: `cmd u8, contador u32, argumentos, assinatura 8 bytes`.

| cmd | Para | Argumento |
|---|---|---|
| 1 ping | os dois | |
| 2 armar, 3 desarmar | veículo | |
| 4 abrir paraquedas | foguete em voo, sem motor; cápsula na atmosfera, abaixo de 9 km | `u8` 0 piloto (ou de freio), 1 principal |
| 5 mudar parâmetro | veículo no chão | `index u8, value f32` |
| 6 listar parâmetros | veículo | |
| 7 apitar, 12 carga útil | veículo | `u8` 0 ou 1 |
| 8 zerar altitude, 9 reiniciar | veículo no chão | |
| 10 cortar a linha | balão subindo | |
| 11 mudar de modo | nave | `u8` state |
| 13 ler a gravação | veículo no chão | `first u16, count u8` (blocos) |
| 14 apagar a gravação | veículo no chão | |
| 15 apontar | nave | `u8` mode |
| 16 girar o alvo | nave | `eixo u8, i16` (0,01°) |
| 17 mudar o giro | nave | `eixo u8, i16` (0,001°/s) |
| 18 empurrar | nave | `i16×3` (mm/s, eixos do corpo); tudo zero cancela o que falta e, perto de uma estação, para em relação ao porto. No pouso com motor, muda a velocidade pedida (x para cima, y à direita, z para a frente), e tudo zero para no ar |
| 19 acender o motor | nave | `f32` (m/s) |
| 20 apagar o motor, 21 soltar do porto | nave | |
| 22 trocar equipamento | nave | `u8` qual, `u8` posição: 0 propulsores (0 todos, 1 fecha o grupo A, 2 fecha o B); 1 sensor de aproximação (0 principal, 1 reserva) |
| 32 armar, 33 desarmar, 34 acender | caixa | |
| 35 sirene | caixa | `u8` 0 ou 1 |

**result:** 0 feito, 1 negado, 2 argumento inválido, 3 comando desconhecido.
**reason:** 1 não está no chão, 2 não está armado, 3 faltam sensores, 4 sem continuidade, 5 bateria fraca,
6 chave desligada, 7 fase errada, 8 inclinado demais, 9 ainda no chão, 10 não é para este veículo.

Os comandos 15 a 22 só são aceitos por uma nave solta do lançador que tenha controle de atitude; sem ele, a resposta
é *faltam sensores*. No modo seguro ela só aceita apontar, trocar equipamento e apagar o motor; enquanto estabiliza, só trocar equipamento e
apagar o motor; na atmosfera não empurra, e no paraquedas também não gira.

### Assinatura

```
assinatura = HMAC-SHA256(chave, apid u16 | sessão u32 | cmd | contador | argumentos)[0..8]
chave      = SHA-256 aplicado 1001 vezes à frase secreta em UTF-8 (frase vazia: 32 zeros, a chave de fábrica)
```

A `sessão` é sorteada pelo receptor a cada partida e anunciada no Status e na mensagem da caixa. O contador
só cresce. Contador igual ao último recebe a mesma confirmação, sem executar de novo: assim a estação
repete o envio quando a confirmação se perde. Contador menor ou assinatura errada não têm resposta.

A telemetria não é cifrada nem assinada: qualquer receptor a lê, e quem tiver um transmissor pode
falsificá-la.

Exemplo: armar, contador 7, sequência 7, frase `boitata`, sessão `0x12345678`.

```
05 18 10 c0 07 03 0e 02 01 01 0c 07 a7 ca fd ba 74 3e 4b b4 c9 83 00
```

## Caixa de ignição

O relé só fecha com tudo isto ao mesmo tempo: chave física ligada, continuidade no ignitor, comando de
armar aceito, comando de acender aceito depois dele, e algum comando ouvido nos últimos 3 s. Armada sem acender
por 120 s, ela desarma. A corrente dura 2 s. A lógica está em `onboard/core/src/pad.rs`.

## Gravação de bordo

A memória é dividida em blocos de 512 bytes, little-endian:

```
"BTL1" | voo u16 | posição no voo u32 | usados u16 | quadros (até 498 bytes) | CRC-16 dos 510 bytes anteriores
```

Dentro dos blocos vão os mesmos quadros do rádio, com o 0x00 no fim; um quadro pode começar num bloco e terminar no
seguinte. Bloco apagado é todo 0xFF. Para ler, a estação pede faixas de blocos com o comando 13, confere a soma de
cada um e pede de novo os que vieram com buraco.

## Gravação `.bvoo`

`BOITATA1\n` e depois registros `tempo u64 (µs desde 1970) | direção u8 (0 recebido, 1 enviado) |
tamanho u16 | bytes crus do rádio`, em big-endian. Um registro cortado no fim é ignorado.

## Controles do simulador

O veículo simulado manda pelo mesmo caminho do rádio o que só existe num treino (`0x300`): a hora do mundo dele, a
velocidade do tempo, o cenário, as falhas, o vento e, numa missão espacial, o plano do piloto automático. Os botões da
interface voltam por `0x030`. São JSON em pedaços de até 120 bytes: `mensagem u8, pedaço u8, total u8, texto`. Os
campos estão em [`simctl.rs`](../bridge/src/simctl.rs).

A ponte só aceita esses pacotes por UDP vindo da própria máquina ou de uma gravação. Por um rádio, são ignorados: nada
de fora mexe no relógio da estação.
