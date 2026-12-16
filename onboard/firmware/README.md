# Firmware

O `boitata-core` na placa [Aracuã-7](https://github.com/DrakRosmann/aracua-7) (STM32H743ZI).

> **Nunca rodou numa placa.** Compila, e as contas dos sensores têm testes no computador. Pinos,
> relógio, barramentos e sentido dos eixos vieram da definição da placa e dos manuais, e precisam de
> conferência na bancada.

## Compilar e gravar

```bash
rustup target add thumbv7em-none-eabihf
BOITATA_KEY="sua frase secreta" cargo build --release
probe-rs run --chip STM32H743ZITx target/thumbv7em-none-eabihf/release/boitata-firmware
```

`BOITATA_CLASS=sonda` compila para balão; o padrão é `foguete`. A frase fica gravada em claro na flash: quem tiver
a placa na mão pode lê-la.

Com o Rust da distribuição, sem `rustup`, e o pacote `rust-src`:

```bash
RUSTC_BOOTSTRAP=1 CARGO_TARGET_THUMBV7EM_NONE_EABIHF_LINKER=ld.lld \
  cargo build --release -Z build-std=core -Z build-std-features=compiler-builtins-mem
```

## Ligações

| O quê | Onde |
|---|---|
| Rádio de telemetria, 57600 | TELEM1 (UART7) |
| GPS u-blox M9, M10 ou F9, 38400 | GPS1 (USART1); o firmware configura o módulo |
| Servo da trava do piloto, ou do corte da linha do balão | ENT1 (PD12): 1000 µs fechado, 2000 µs aberto |
| Servo da trava do principal | ENT2 (PD13) |
| Chaves que confirmam as travas | ENT_SW1 e ENT_SW2: fechadas para o terra com a trava no lugar |
| Solenoides, ligados durante o pulso de abertura | ENT_SOL1 e ENT_SOL2 |
| Carga útil | PINIO1 (PG5) |

A placa **não tem saída para carga pirotécnica**: falta o circuito de corrente, a continuidade e a chave de
segurança. Não ligue ignitor nem carga de ejeção nela.

O eixo x da placa aponta para o nariz. Se estiver ao contrário, a inclinação aparece perto de 180° e o
veículo recusa armar.

## Limites

* A gravação de bordo usa 896 KB da flash interna, na metade que não tem o programa. Dá para alguns voos comuns ou
  um de balão. Ela é apagada só por comando, e o apagamento acontece na partida seguinte: o veículo reinicia sozinho.
* A retomada depois de um reinício usa a RAM de backup. Ela aguenta quedas de tensão curtas, não a falta completa
  de energia: nesse caso o veículo liga como novo.
* O acelerômetro satura em 16 g. Para motores mais fortes ele precisa ser trocado.
* Sem as chaves das travas ligadas, o foguete recusa armar por falta de continuidade.
* Os parâmetros ficam no último setor da flash, e o setor só é apagado ao ligar.

## Conferir na bancada, nesta ordem

1. Sem servos: a estação mostra telemetria, e a inclinação segue a placa na mão.
2. A pressão bate com outro barômetro e a tensão bate com o multímetro.
3. Com os servos e sem carga: a trava fecha ao ligar e não se mexe ao reiniciar.
4. Desligue cada sensor: o veículo recusa armar.
5. Numa câmara de vácuo simples, o piloto abre no apogeu simulado e o principal na altura escolhida.
6. Aperte o reset com o veículo parado e desarmado, e depois armado: ele volta desarmado e não abre nada.
7. Na câmara de vácuo, aperte o reset durante a descida: o evento "Computador reiniciou em voo e continuou" aparece, e o
   principal ainda abre na altura certa.
8. Baixe a gravação desse teste em Analisar → Gravação de bordo, apague a memória e confira que ela voltou a zero.
