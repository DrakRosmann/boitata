# Boitatá

Estação de solo para o que sobe: foguetes de modelismo e de sondagem, sondas em balão e CubeSats. Faz a
contagem, mostra a telemetria, prevê o voo e o pouso, ajuda a achar o veículo no mato e acompanha naves em
órbita. Vem com o programa do computador de bordo e com um veículo simulado para treinar sem hardware.

O nome é o da cobra de fogo das lendas brasileiras. O projeto deriva da estação do drone
[Aracuã-7](https://github.com/DrakRosmann/aracua-7).

![Contagem em T−9 s, com todos os critérios em GO](docs/img/lancar.jpg)

> **Antes de usar com foguete de verdade, leia [Limites e segurança](#limites-e-segurança).** Este programa
> nunca voou. Tudo aqui foi testado só com o veículo simulado.

## Experimentar

Com Rust e Node.js 22:

```bash
./iniciar-teste.sh                                     # Linux e macOS
./iniciar-teste.sh --preset balao --time-scale 10      # balão, dez vezes mais rápido
iniciar-teste.bat                                      # Windows
```

No Linux a ponte precisa da `libudev` (`libudev-dev` no Debian e Ubuntu, `systemd-devel` no Fedora). O app
desktop junta tudo numa janela: veja [`desktop/`](desktop/).

## O que faz

**Lançar.** Contagem regressiva com esperas programadas, lista de verificação e votação GO ou NO-GO. A
estação confere sozinha telemetria, sensores, bateria, GPS, vento, rajada, continuidade, inclinação e
se 95% dos pousos previstos cabem na área de segurança. Um critério que falha segura a contagem.

**Voo.** Mapa com o rastro, altura medida sobre a prevista, sequência de eventos e anúncio por voz. O pouso é
recalculado durante a descida. Depois, a tela guia a pessoa até o veículo, com direção e distância, e o mapa
funciona sem internet se for baixado antes.

![Descida no paraquedas piloto, com o pouso previsto](docs/img/voo.jpg)

**Planejar.** Até quatro estágios, curvas de motor em `.eng` (as do ThrustCurve.org), paraquedas, vento por camadas
digitado ou previsto, e cem voos sorteados para mostrar onde o foguete pode cair.

**Órbita.** Próximas passagens, azimute e elevação, Doppler e frequência a sintonizar, rotor de antena pelo Hamlib
e os modos da nave. Os elementos vêm do CelesTrak, de um TLE colado ou do GPS de bordo.

![Passagem de um CubeSat sobre a estação](docs/img/orbita.jpg)

**Analisar.** Gráficos, exportação em CSV e KML, diário de voos. Tudo o que passa pelo rádio é gravado e pode
ser reproduzido.

A interface está em português e inglês, com tema claro e escuro.

## Ligar num veículo

```bash
cargo run --release -p boitata-bridge --bin boitata-bridge -- --link serial:/dev/ttyUSB0:57600
```

Também aceita `udpin:`, `udpout:` e `tcpout:`. Há três caminhos para o lado de bordo:

* o firmware de [`onboard/firmware`](onboard/firmware/), na placa Aracuã-7;
* o seu computador de bordo, falando o [protocolo](docs/protocolo.md);
* só um rastreador GPS que mande NMEA pelo rádio: dá mapa, altura e recuperação, sem comandos.

Em **Configurar → Estação**, defina a frase secreta, a mesma do veículo. Sem ela vale a chave de
fábrica, que é pública.

## Limites e segurança

* **Não há guiagem.** O programa não dirige foguete nenhum, e não vai passar a dirigir. Ele mede, prevê, abre
  paraquedas e comanda a ignição.
* **O firmware compila, mas nunca rodou numa placa.** Teste em bancada, sem motor e sem carga de
  ejeção, antes de qualquer voo. Voe com um altímetro comercial independente abrindo os paraquedas.
* **Se o computador de bordo reiniciar em voo**, ele volta ao estado "no chão", desarmado, e não abre nada. Mais uma
  razão para o altímetro independente.
* **A caixa de ignição existe só como lógica e simulação.** Não há firmware nem esquema elétrico para
  ela. Sem uma caixa, escolha **À mão** em Configurar → Contagem: a estação só conta, e o disparo é do
  sistema de lançamento do seu clube.
* **A previsão é um modelo de ponto.** Não calcula centro de pressão, estabilidade nem resistência da
  estrutura. Use o OpenRocket ou outro programa do tipo para projetar.
* **Os motores "Genérico" são curvas inventadas** para exemplo. Importe a curva do motor que você vai usar.
* **A telemetria não é cifrada nem autenticada.** Só os comandos são assinados.
* **A lei é sua responsabilidade.** Lançar foguetes e balões exige autorização do espaço aéreo (no
  Brasil, do DECEA) e, conforme o motor e a frequência de rádio, outras licenças. A lista de verificação lembra
  disso, mas não confere nada.

## Desenvolver

```bash
cargo test                       # núcleo de bordo, ponte e voos completos
cargo build --bins && node tests/simulador.mjs     # ponta a ponta; ONLY=texto filtra
cd gcs-web && npm ci && npm test && npm run dev    # interface
```

Como as partes se encaixam: [docs/arquitetura.md](docs/arquitetura.md).

## Licença

[MIT](LICENSE). As imagens de satélite nas telas são © Esri, Maxar e Earthstar Geographics.
