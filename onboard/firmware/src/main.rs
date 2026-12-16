//! Computador de bordo da Boitatá na placa Aracuã-7 (STM32H743ZI).
//!
//! Aqui só há pinos e barramentos. Quem decide é o `boitata-core`, o mesmo código que o veículo
//! simulado roda. Compila, mas **ainda não foi testado numa placa**: veja o README desta pasta
//! antes de ligar qualquer coisa às saídas.
#![no_std]
#![no_main]

mod backup;

use boitata_core::{
    auth,
    drivers::{dps310, icm42688, ina238, ubx},
    fc::{FlightComputer, Gps, Sensors, TxQueue},
    frame::{Deframer, Item, Packet},
    log,
    msg::{Class, State},
    params, store,
};
use cortex_m::peripheral::SCB;
use embassy_executor::Spawner;
use embassy_stm32::{
    Peri, bind_interrupts,
    flash::{Blocking, Flash},
    gpio::{Input, Level, Output, OutputType, Pull, Speed},
    i2c::{self, I2c},
    mode, peripherals, rng,
    spi::{self, Spi},
    time::{hz, khz, mhz},
    timer::simple_pwm::{PwmPin, SimplePwm},
    usart::{self, BufferedUart, BufferedUartRx, BufferedUartTx},
    wdg::IndependentWatchdog,
};
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, channel::Channel, signal::Signal};
use embassy_time::{Duration, Instant, Ticker, Timer};
use embedded_io_async::{Read, Write};
use panic_reset as _;
use static_cell::StaticCell;

/// Frase secreta, definida ao compilar: `BOITATA_KEY="…" cargo build --release`.
const KEY: &str = match option_env!("BOITATA_KEY") {
    Some(k) => k,
    None => "",
};
/// Shunt do monitor de energia da placa, ohm.
const SHUNT: f32 = 0.000_25;
/// Servos das travas, em µs de pulso.
const CLOSED_US: u32 = 1000;
const OPEN_US: u32 = 2000;
/// Último setor do banco 2, longe do programa: gravar nele não para a execução.
const STORE_AT: u32 = 2 * 1024 * 1024 - STORE_SIZE;
const STORE_SIZE: u32 = 128 * 1024;
/// O resto do banco 2 guarda os voos: 896 KB.
const LOG_AT: u32 = 1024 * 1024;
const LOG_SIZE: u32 = STORE_AT - LOG_AT;
const FLASH_BASE: u32 = 0x0800_0000;

bind_interrupts!(struct Irqs {
    UART7 => usart::BufferedInterruptHandler<peripherals::UART7>;
    USART1 => usart::BufferedInterruptHandler<peripherals::USART1>;
    RNG => rng::InterruptHandler<peripherals::RNG>;
});

static COMMANDS: Channel<CriticalSectionRawMutex, Packet, 8> = Channel::new();
static TELEMETRY: Channel<CriticalSectionRawMutex, Packet, 16> = Channel::new();
static GPS: Signal<CriticalSectionRawMutex, Gps> = Signal::new();

type Bus = I2c<'static, mode::Blocking, i2c::Master>;

fn clocks() -> embassy_stm32::Config {
    use embassy_stm32::rcc::*;
    let mut c = embassy_stm32::Config::default();
    // Cristal de 16 MHz. 400 MHz na CPU serve em qualquer revisão do chip.
    c.rcc.hse = Some(Hse { freq: mhz(16), mode: HseMode::Oscillator });
    c.rcc.hsi48 = Some(Default::default());
    c.rcc.pll1 = Some(Pll { source: PllSource::HSE, prediv: PllPreDiv::DIV2, mul: PllMul::MUL100, fracn: None, divp: Some(PllDiv::DIV2), divq: Some(PllDiv::DIV8), divr: None });
    c.rcc.sys = Sysclk::PLL1_P;
    c.rcc.ahb_pre = AHBPrescaler::DIV2;
    c.rcc.apb1_pre = APBPrescaler::DIV2;
    c.rcc.apb2_pre = APBPrescaler::DIV2;
    c.rcc.apb3_pre = APBPrescaler::DIV2;
    c.rcc.apb4_pre = APBPrescaler::DIV2;
    c.rcc.voltage_scale = VoltageScale::Scale1;
    c
}

struct Imu {
    spi: Spi<'static, mode::Blocking, spi::mode::Master>,
    cs: Output<'static>,
    ok: bool,
}

impl Imu {
    fn write(&mut self, (reg, v): (u8, u8)) {
        self.cs.set_low();
        let _ = self.spi.blocking_write(&[reg, v]);
        self.cs.set_high();
    }
    fn read<const N: usize>(&mut self, reg: u8) -> Option<[u8; N]> {
        let mut b = [0u8; N];
        self.cs.set_low();
        let r = self.spi.blocking_write(&[reg | 0x80]).and_then(|()| self.spi.blocking_read(&mut b));
        self.cs.set_high();
        r.ok().map(|()| b)
    }
    async fn start(&mut self) {
        self.write(icm42688::RESET);
        Timer::after_millis(2).await;
        self.ok = self.read::<1>(icm42688::WHO_AM_I) == Some([icm42688::ID]);
        if self.ok {
            for w in icm42688::SETUP {
                self.write(w);
            }
            Timer::after_millis(50).await;
        }
    }
    fn sample(&mut self) -> Option<icm42688::Sample> {
        if !self.ok {
            return None;
        }
        icm42688::decode(&self.read::<14>(icm42688::DATA)?)
    }
}

/// Barômetro e monitor de energia, no I2C interno.
struct Slow {
    bus: Bus,
    cal: Option<dps310::Calib>,
    last: Option<(u32, f32, f32)>,
    bad: u8,
}

impl Slow {
    fn reg<const N: usize>(&mut self, addr: u8, reg: u8) -> Option<[u8; N]> {
        let mut b = [0u8; N];
        self.bus.blocking_write_read(addr, &[reg], &mut b).ok().map(|()| b)
    }
    fn set(&mut self, (reg, v): (u8, u8)) {
        let _ = self.bus.blocking_write(dps310::ADDR, &[reg, v]);
    }
    async fn start(&mut self) {
        self.cal = None;
        self.bad = 0;
        self.set(dps310::RESET);
        Timer::after_millis(50).await;
        if self.reg::<1>(dps310::ADDR, dps310::ID_REG) != Some([dps310::ID]) {
            return;
        }
        for _ in 0..10 {
            if self.reg::<1>(dps310::ADDR, dps310::MEAS).is_some_and(|b| b[0] & dps310::READY == dps310::READY) {
                break;
            }
            Timer::after_millis(10).await;
        }
        for w in dps310::TEMP_FIX {
            self.set(w);
        }
        let (Some(c), Some(src)) = (self.reg(dps310::ADDR, dps310::COEF), self.reg::<1>(dps310::ADDR, dps310::COEF_SRC)) else { return };
        for w in dps310::setup(src[0]) {
            self.set(w);
        }
        self.cal = Some(dps310::Calib::decode(&c));
        Timer::after_millis(100).await;
    }
    /// Uma falha isolada repete a última leitura; depois de 0,25 s o barômetro conta como fora do
    /// ar, mas continua a ser consultado: em voo ele pode voltar.
    fn pressure(&mut self, now: u32) -> Option<(f32, f32)> {
        let cal = self.cal?;
        match self.reg::<6>(dps310::ADDR, dps310::DATA).and_then(|d| cal.convert(&d)) {
            Some((p, t)) => {
                self.last = Some((now, p, t));
                self.bad = 0;
            }
            None => self.bad = self.bad.saturating_add(1),
        }
        self.last.filter(|l| now.wrapping_sub(l.0) < 250).map(|l| (l.1, l.2))
    }
}

/// Lê a flash sem travar num trecho que ficou pela metade: um erro duplo de ECC viraria falha de
/// barramento, e a placa reiniciaria para sempre.
fn quiet_read(at: u32, b: &mut [u8]) {
    const BFHFNMIGN: u32 = 1 << 8;
    // SAFETY: endereços dentro da flash (quem chama confere); CCR volta ao valor de antes, e as
    // interrupções ficam paradas só por esta cópia curta.
    unsafe {
        let scb = &*SCB::PTR;
        let ccr = scb.ccr.read();
        core::arch::asm!("cpsid f");
        scb.ccr.write(ccr | BFHFNMIGN);
        cortex_m::asm::dsb();
        for (i, x) in b.iter_mut().enumerate() {
            *x = ((FLASH_BASE + at) as *const u8).add(i).read_volatile();
        }
        cortex_m::asm::dsb();
        scb.ccr.write(ccr);
        core::arch::asm!("cpsie f");
    }
}

/// Parâmetros no último setor e, antes dele, a gravação dos voos.
struct Disk {
    flash: Flash<'static, Blocking>,
    next: u32,
}

impl Disk {
    /// Lê os parâmetros. Só aqui, com o veículo parado na bancada ou na rampa, o setor é apagado.
    fn open(flash: Flash<'static, Blocking>, flying: bool) -> (Disk, params::Params) {
        let (found, next) = store::scan(STORE_SIZE, |at, b| {
            quiet_read(STORE_AT + at, b);
            true
        });
        let p = found.unwrap_or_default();
        let mut d = Disk { flash, next };
        // No meio de um voo retomado não há tempo para apagar nada.
        if !flying && next + 64 * store::RECORD as u32 > STORE_SIZE && d.flash.blocking_erase(STORE_AT, STORE_AT + STORE_SIZE).is_ok() {
            d.next = 0;
            d.save(&p);
        }
        (d, p)
    }
    fn save(&mut self, p: &params::Params) {
        if self.next + store::RECORD as u32 <= STORE_SIZE {
            let _ = self.flash.blocking_write(STORE_AT + self.next, &store::encode(p));
            self.next += store::RECORD as u32;
        }
    }
    fn erase_log(&mut self) {
        let _ = self.flash.blocking_erase(LOG_AT, LOG_AT + LOG_SIZE);
    }
}

impl log::Medium for Disk {
    fn size(&self) -> u32 {
        LOG_SIZE
    }
    fn read(&mut self, at: u32, b: &mut [u8]) -> bool {
        let ok = at + b.len() as u32 <= LOG_SIZE;
        if ok {
            quiet_read(LOG_AT + at, b);
        }
        ok
    }
    fn write(&mut self, at: u32, b: &[u8; log::WORD]) -> bool {
        at + log::WORD as u32 <= LOG_SIZE && self.flash.blocking_write(LOG_AT + at, b).is_ok()
    }
}

#[embassy_executor::task]
async fn radio_rx(mut rx: BufferedUartRx<'static>) {
    let mut d = Deframer::new();
    let mut b = [0u8; 64];
    loop {
        // Erro de linha (ruído, velocidade errada): os bytes seguintes voltam a sincronizar.
        let Ok(n) = rx.read(&mut b).await else { continue };
        for x in &b[..n] {
            if let Some(Item::Packet(p)) = d.push(*x) {
                let _ = COMMANDS.try_send(p);
            }
        }
    }
}

#[embassy_executor::task]
async fn radio_tx(mut tx: BufferedUartTx<'static>) {
    loop {
        let p = TELEMETRY.receive().await;
        let _ = tx.write_all(&p.to_frame()).await;
    }
}

#[embassy_executor::task]
async fn gps(uart: BufferedUart<'static>) {
    let (mut tx, mut rx) = uart.split();
    let mut parser = ubx::Parser::new();
    let mut b = [0u8; 64];
    let mut heard = Instant::MIN;
    let mut asked = Instant::MIN;
    loop {
        // Sem NAV-PVT há 3 s (módulo recém-ligado ou reiniciado): configura de novo.
        if heard.elapsed() > Duration::from_secs(3) && asked.elapsed() > Duration::from_secs(3) {
            let _ = tx.write_all(&ubx::setup()).await;
            asked = Instant::now();
        }
        let Ok(Ok(n)) = embassy_time::with_timeout(Duration::from_secs(1), rx.read(&mut b)).await else { continue };
        for x in &b[..n] {
            if let Some(g) = parser.push(*x) {
                heard = Instant::now();
                GPS.signal(g);
            }
        }
    }
}

fn uart<T: usart::Instance>(
    port: Peri<'static, T>,
    rx: Peri<'static, impl usart::RxPin<T>>,
    tx: Peri<'static, impl usart::TxPin<T>>,
    irq: impl embassy_stm32::interrupt::typelevel::Binding<T::Interrupt, usart::BufferedInterruptHandler<T>> + 'static,
    buf: &'static mut ([u8; 512], [u8; 512]),
    baud: u32,
) -> BufferedUart<'static> {
    let mut c = usart::Config::default();
    c.baudrate = baud;
    // Só falha com velocidade impossível, e as duas são constantes daqui.
    BufferedUart::new(port, rx, tx, &mut buf.0, &mut buf.1, irq, c).unwrap()
}

#[embassy_executor::main]
async fn main(spawner: Spawner) {
    let p = embassy_stm32::init(clocks());

    // Saídas primeiro, todas no estado seguro. O trilho dos servos só liga com o pulso de
    // "fechado" já saindo.
    let mut solenoid = [Output::new(p.PG2, Level::Low, Speed::Low), Output::new(p.PG3, Level::Low, Speed::Low)];
    let mut vservo = Output::new(p.PG8, Level::Low, Speed::Low);
    let mut payload = Output::new(p.PG5, Level::Low, Speed::Low);
    let mut led_ok = Output::new(p.PE3, Level::Low, Speed::Low);
    let mut led_armed = Output::new(p.PG7, Level::Low, Speed::Low);
    let servo1 = PwmPin::new(p.PD12, OutputType::PushPull);
    let servo2 = PwmPin::new(p.PD13, OutputType::PushPull);
    let mut servos = SimplePwm::new(p.TIM4, Some(servo1), Some(servo2), None, None, hz(50), Default::default());
    let full = servos.max_duty_cycle();
    let duty = |us: u32| (full as u64 * us as u64 / 20_000) as u32;
    servos.ch1().set_duty_cycle(duty(CLOSED_US));
    servos.ch2().set_duty_cycle(duty(CLOSED_US));
    servos.ch1().enable();
    servos.ch2().enable();
    Timer::after_millis(50).await;
    vservo.set_high();
    let beep = PwmPin::new(p.PA15, OutputType::PushPull);
    let mut buzzer = SimplePwm::new(p.TIM2, Some(beep), None, None, None, hz(2700), Default::default());
    buzzer.ch1().set_duty_cycle_percent(50);
    // Chaves das travas: fecham para o terra com a trava no lugar.
    let latch = [Input::new(p.PF0, Pull::Up), Input::new(p.PF1, Pull::Up)];

    let mut c = spi::Config::default();
    c.mode = spi::MODE_3;
    c.frequency = mhz(8);
    let mut imu = Imu { spi: Spi::new_blocking(p.SPI1, p.PA5, p.PD7, p.PA6, c), cs: Output::new(p.PC15, Level::High, Speed::VeryHigh), ok: false };
    let mut c = i2c::Config::default();
    c.frequency = khz(400);
    c.timeout = Duration::from_millis(3);
    let mut slow = Slow { bus: I2c::new_blocking(p.I2C2, p.PB10, p.PB11, c), cal: None, last: None, bad: 0 };

    static RADIO: StaticCell<([u8; 512], [u8; 512])> = StaticCell::new();
    static NAV: StaticCell<([u8; 512], [u8; 512])> = StaticCell::new();
    let (tx, rx) = uart(p.UART7, p.PE7, p.PE8, Irqs, RADIO.init(([0; 512], [0; 512])), 57_600).split();
    // 38400 é a velocidade de fábrica dos módulos M9, M10 e F9.
    let nav = uart(p.USART1, p.PA10, p.PA9, Irqs, NAV.init(([0; 512], [0; 512])), 38_400);
    spawner.spawn(radio_rx(rx).unwrap());
    spawner.spawn(radio_tx(tx).unwrap());
    spawner.spawn(gps(nav).unwrap());

    // Sessão sorteada a cada partida: um comando gravado no voo anterior não vale neste.
    let session = rng::Rng::new(p.RNG, Irqs).next_u32();
    let class = if option_env!("BOITATA_CLASS") == Some("sonda") { Class::Probe } else { Class::Rocket };
    // A foto do voo, se a placa reiniciou no meio de um.
    let (mut backup, warm) = backup::Backup::open();
    let snapshot = backup.load().filter(|s| s.class == class);
    let (mut disk, saved) = Disk::open(Flash::new_blocking(p.FLASH), snapshot.is_some());
    if backup.take_erase() && snapshot.is_none() {
        disk.erase_log();
    }
    static REC: StaticCell<log::Recorder> = StaticCell::new();
    let rec = REC.init(log::Recorder::empty());
    rec.open(&mut disk);
    static FC: StaticCell<FlightComputer> = StaticCell::new();
    let fc = FC.init(FlightComputer::new(class, auth::key_from_phrase(KEY), session));
    fc.params = saved;
    if let Some(s) = snapshot {
        fc.wake(s, warm);
    }
    let mut resumed = false;
    let mut crc = fc.params.crc();
    let mut changed: Option<u32> = None;

    imu.start().await;
    slow.start().await;

    let mut dog = IndependentWatchdog::new(p.IWDG1, 1_000_000);
    dog.unleash();

    let mut queue = TxQueue::new();
    let mut opened = [false; 2];
    let (mut volts, mut amps) = (0.0, 0.0);
    let mut sum = ([0.0f32; 3], [0.0f32; 3], 0u8);
    let mut tick = 0u32;
    let mut ticker = Ticker::every(Duration::from_millis(2));
    loop {
        ticker.next().await;
        tick = tick.wrapping_add(1);
        // 500 leituras por segundo da IMU, de cinco em cinco: a média tira parte da vibração.
        if let Some(s) = imu.sample() {
            for i in 0..3 {
                sum.0[i] += s.acc[i];
                sum.1[i] += s.gyro[i];
            }
            sum.2 += 1;
        }
        if !tick.is_multiple_of(5) {
            // Uma palavra por volta: 16 KB/s, o quádruplo do que a subida gera.
            rec.write(&mut disk);
            continue;
        }
        dog.pet();
        let now = Instant::now().as_millis() as u32;
        let mean = |v: [f32; 3]| (sum.2 > 0).then(|| v.map(|x| x / sum.2 as f32));
        let (acc, gyro) = (mean(sum.0), mean(sum.1));
        sum = Default::default();
        let baro = slow.pressure(now);
        if tick.is_multiple_of(50) {
            if let Some(b) = slow.reg(ina238::ADDR, ina238::BUS) {
                volts = ina238::volts(b);
            }
            if let Some(b) = slow.reg(ina238::ADDR, ina238::SHUNT) {
                amps = ina238::amps(b, SHUNT);
            }
        }
        let locked = [latch[0].is_low(), latch[1].is_low()];
        let sensors = Sensors {
            t_ms: now,
            acc,
            gyro,
            pressure: baro.map(|b| b.0),
            temp_c: baro.map_or(0.0, |b| b.1),
            gps: GPS.try_take(),
            batt_v: volts,
            batt_a: amps,
            ready: locked,
            opened: locked.map(|l| !l),
            logging: rec.ok(),
            ..Default::default()
        };
        while let Ok(p) = COMMANDS.try_receive() {
            fc.command(&p, &mut queue);
        }
        let out = fc.step(&sensors, &mut queue);
        let snapshot = fc.snapshot();
        backup.save(snapshot);
        if fc.resumes > 0 && !resumed {
            // As travas que o voo já tinha aberto continuam abertas.
            resumed = true;
            opened = snapshot.map_or([false; 2], |s| s.commanded);
        }
        let erase = rec.step(fc, &mut queue, &mut disk);

        // O servo fica aberto depois do pulso; volta a fechar no chão, para a próxima montagem.
        let ground = matches!(fc.state, State::Boot | State::Ground);
        for i in 0..2 {
            opened[i] = out.deploy[i] || (opened[i] && !ground);
            solenoid[i].set_level(out.deploy[i].into());
        }
        servos.ch1().set_duty_cycle(duty(if opened[0] { OPEN_US } else { CLOSED_US }));
        servos.ch2().set_duty_cycle(duty(if opened[1] { OPEN_US } else { CLOSED_US }));
        if out.buzzer { buzzer.ch1().enable() } else { buzzer.ch1().disable() }
        payload.set_level(out.payload.into());
        led_ok.set_level((acc.is_some() && baro.is_some() && now % 1000 < 100).into());
        led_armed.set_level((!ground && fc.state != State::Landed).into());

        // Rádio lento: o que não cabe espera na fila do núcleo, que descarta o mais velho.
        while !TELEMETRY.is_full() {
            let Some(p) = queue.pop_front() else { break };
            let _ = TELEMETRY.try_send(p);
        }

        if fc.state == State::Ground {
            // Grava 2 s depois da última mudança, e só no chão.
            let c = fc.params.crc();
            if c != crc {
                crc = c;
                changed = Some(now);
            }
            if changed.is_some_and(|t| now.wrapping_sub(t) > 2000) {
                changed = None;
                disk.save(&fc.params);
            }
            // Sensor que não respondeu: começa de novo, mas nunca depois de armado.
            if tick.is_multiple_of(1000) {
                if acc.is_none() {
                    imu.start().await;
                    dog.pet();
                }
                if baro.is_none() {
                    slow.start().await;
                    dog.pet();
                }
                ticker.reset();
            }
        }
        if erase {
            backup.ask_erase();
        }
        if out.reboot || erase {
            // Dá tempo de a confirmação sair pelo rádio.
            Timer::after_millis(200).await;
            SCB::sys_reset();
        }
    }
}
