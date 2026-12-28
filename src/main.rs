extern crate sdl2;
use sdl2::audio::{AudioCallback, AudioSpecDesired};
use sdl2::event::Event;
use sdl2::keyboard::Keycode;
use sdl2::keyboard::Scancode;
use sdl2::pixels::Color;
use sdl2::rect::Rect;
use std::thread;
use std::time::{Duration, Instant};

const START: usize = 0x200;
const FPS: u64 = 60;
const CYCLES_PER_FRAME: usize = 10;

/// Font set for emulator ranged from 0-F.
const FONTSET: [u8; 80] = [
    0xF0, 0x90, 0x90, 0x90, 0xF0, // 0
    0x20, 0x60, 0x20, 0x20, 0x70, // 1
    0xF0, 0x10, 0xF0, 0x80, 0xF0, // 2
    0xF0, 0x10, 0xF0, 0x10, 0xF0, // 3
    0x90, 0x90, 0xF0, 0x10, 0x10, // 4
    0xF0, 0x80, 0xF0, 0x10, 0xF0, // 5
    0xF0, 0x80, 0xF0, 0x90, 0xF0, // 6
    0xF0, 0x10, 0x20, 0x40, 0x40, // 7
    0xF0, 0x90, 0xF0, 0x90, 0xF0, // 8
    0xF0, 0x90, 0xF0, 0x10, 0xF0, // 9
    0xF0, 0x90, 0xF0, 0x90, 0x90, // A
    0xE0, 0x90, 0xE0, 0x90, 0xE0, // B
    0xF0, 0x80, 0x80, 0x80, 0xF0, // C
    0xE0, 0x90, 0x90, 0x90, 0xE0, // D
    0xF0, 0x80, 0xF0, 0x80, 0xF0, // E
    0xF0, 0x80, 0xF0, 0x80, 0x80, // F
];

const KEY_MAP: [Scancode; 16] = [
    Scancode::X,    // 0x0
    Scancode::Num1, // 0x1
    Scancode::Num2, // 0x2
    Scancode::Num3, // 0x3
    Scancode::Q,    // 0x4
    Scancode::W,    // 0x5
    Scancode::E,    // 0x6
    Scancode::A,    // 0x7
    Scancode::S,    // 0x8
    Scancode::D,    // 0x9
    Scancode::Z,    // 0xA
    Scancode::C,    // 0xB
    Scancode::Num4, // 0xC
    Scancode::R,    // 0xD
    Scancode::F,    // 0xE
    Scancode::V,    // 0xF
];

struct SquareWave {
    phase_inc: f32,
    phase: f32,
    volume: f32,
}

impl AudioCallback for SquareWave {
    type Channel = f32;

    fn callback(&mut self, out: &mut [f32]) {
        for sample in out.iter_mut() {
            *sample = if self.phase < 0.5 {
                self.volume
            } else {
                -self.volume
            };
            self.phase = (self.phase + self.phase_inc) % 1.0;
        }
    }
}

/// Emulator CPU
struct Cpu {
    memory: [u8; 4096],
    v: [u8; 16], // registers V0..VF
    i: u16,      // index register
    pc: u16,     // program counter
    stack: [u16; 16],
    sp: usize, // stack pointer
    display: [bool; 64 * 32],
    delay_timer: u8,
    sound_timer: u8,
    keypad: [bool; 16],
    key_mem: Option<u8>,
}

impl Cpu {
    fn new() -> Self {
        Cpu {
            memory: [0; 4096],
            v: [0; 16],
            i: 0,
            pc: START as u16,
            stack: [0; 16],
            sp: 0,
            display: [false; 64 * 32],
            delay_timer: 0,
            sound_timer: 0,
            keypad: [false; 16],
            key_mem: None,
        }
    }

    fn fetch(&mut self) -> u16 {
        let b1 = self.memory[self.pc as usize] as u16;
        let b2 = self.memory[(self.pc + 1) as usize] as u16;

        let opcode = (b1 << 8) | b2;

        self.pc += 2;

        opcode
    }

    fn load_rom(&mut self, path: &str) -> Result<(), std::io::Error> {
        let bytes = std::fs::read(path)?;
        if self.memory.len() < bytes.len() + START {
            Err(std::io::Error::other("rom exceeded emulator's memory"))
        } else {
            self.memory[START..(START + bytes.len())].copy_from_slice(&bytes);
            Ok(())
        }
    }

    fn tick_timers(&mut self) {
        if self.delay_timer > 0 {
            self.delay_timer -= 1;
        }
        if self.sound_timer > 0 {
            self.sound_timer -= 1;
        }
    }

    fn execute(&mut self, opcode: u16) {
        let nibbles = (
            (opcode & 0xF000) >> 12,
            (opcode & 0x0F00) >> 8,
            (opcode & 0x00F0) >> 4,
            (opcode & 0x000F),
        );
        let x = ((opcode & 0x0F00) >> 8) as usize;
        let y = ((opcode & 0x00F0) >> 4) as usize;
        let nn = (opcode & 0x00FF) as u8;
        let nnn = opcode & 0x0FFF;

        match nibbles {
            (0x0, 0x0, 0xE, 0x0) => {
                self.display.fill(false);
            }
            (0x0, 0x0, 0xE, 0xE) => {
                self.sp -= 1;
                self.pc = self.stack[self.sp];
            }
            (0x0, _, _, _) => {}
            (0x1, _, _, _) => {
                self.pc = nnn;
            }
            (0x2, _, _, _) => {
                self.stack[self.sp] = self.pc;
                self.sp += 1;
                self.pc = nnn;
            }
            (0x3, _, _, _) => {
                if self.v[x] == nn {
                    self.pc += 2;
                }
            }
            (0x4, _, _, _) => {
                if self.v[x] != nn {
                    self.pc += 2;
                }
            }
            (0x5, _, _, 0x0) => {
                if self.v[x] == self.v[y] {
                    self.pc += 2;
                }
            }
            (0x6, _, _, _) => {
                self.v[x] = nn;
            }
            (0x7, _, _, _) => {
                self.v[x] = self.v[x].wrapping_add(nn);
            }
            (0x8, _, _, 0x0) => {
                self.v[x] = self.v[y];
            }
            (0x8, _, _, 0x1) => {
                self.v[x] |= self.v[y];
                self.v[0xF] = 0;
            }
            (0x8, _, _, 0x2) => {
                self.v[x] &= self.v[y];
                self.v[0xF] = 0;
            }
            (0x8, _, _, 0x3) => {
                self.v[x] ^= self.v[y];
                self.v[0xF] = 0;
            }
            (0x8, _, _, 0x4) => {
                let (sum, carry) = self.v[x].overflowing_add(self.v[y]);
                self.v[x] = sum;
                self.v[0xF] = if carry { 1 } else { 0 };
            }
            (0x8, _, _, 0x5) => {
                let (diff, borrowed) = self.v[x].overflowing_sub(self.v[y]);
                self.v[x] = diff;
                self.v[0xF] = if borrowed { 0 } else { 1 };
            }
            (0x8, _, _, 0x6) => {
                self.v[x] = self.v[y];
                let shifted_out = self.v[x] & 1;
                self.v[x] >>= 1;
                self.v[0xF] = shifted_out;
            }
            (0x8, _, _, 0x7) => {
                let (diff, borrowed) = self.v[y].overflowing_sub(self.v[x]);
                self.v[x] = diff;
                self.v[0xF] = if borrowed { 0 } else { 1 };
            }
            (0x8, _, _, 0xE) => {
                self.v[x] = self.v[y];
                let shifted_out = (self.v[x] & 0x80) >> 7;
                self.v[x] <<= 1;
                self.v[0xF] = shifted_out;
            }
            (0x9, _, _, 0x0) => {
                if self.v[x] != self.v[y] {
                    self.pc += 2;
                }
            }
            (0xA, _, _, _) => {
                self.i = nnn;
            }
            (0xB, _, _, _) => {
                self.pc = nnn + self.v[0x0] as u16;
            }
            (0xC, _, _, _) => {
                let byte: u8 = rand::random();
                self.v[x] = byte & nn;
            }
            (0xD, _, _, _) => {
                let n = (opcode & 0x000F) as usize;
                let x_pos = self.v[x] as usize % 64;
                let y_pos = self.v[y] as usize % 32;

                self.v[0xF] = 0;
                for row in 0..n {
                    let byte = self.memory[self.i as usize + row];
                    for col in 0..8 {
                        let bit = (byte >> (7 - col)) & 1;
                        let px = x_pos + col;
                        let py = y_pos + row;
                        if px >= 64 || py >= 32 {
                            continue;
                        }
                        if bit == 1 {
                            let idx = py * 64 + px;
                            if self.display[idx] {
                                self.v[0xF] = 1;
                            }
                            self.display[idx] ^= true;
                        }
                    }
                }
            }
            (0xE, _, 0x9, 0xE) => {
                let key = self.v[x] & 0x0F;
                if self.keypad[key as usize] {
                    self.pc += 2;
                }
            }
            (0xE, _, 0xA, 0x1) => {
                let key = self.v[x] & 0x0F;
                if !self.keypad[key as usize] {
                    self.pc += 2;
                }
            }
            (0xF, _, 0x0, 0x7) => {
                self.v[x] = self.delay_timer;
            }
            (0xF, _, 0x0, 0xA) => match self.key_mem {
                Some(k) => {
                    if self.keypad[k as usize] {
                        self.pc -= 2;
                    } else {
                        self.v[x] = k;
                        self.key_mem = None;
                    }
                }
                None => {
                    for i in 0..16 {
                        if self.keypad[i] {
                            self.key_mem = Some(i as u8);
                            break;
                        }
                    }
                    self.pc -= 2;
                }
            },
            (0xF, _, 0x1, 0xE) => {
                self.i += self.v[x] as u16;
            }
            (0xF, _, 0x1, 0x5) => {
                self.delay_timer = self.v[x];
            }
            (0xF, _, 0x1, 0x8) => {
                self.sound_timer = self.v[x];
            }
            (0xF, _, 0x2, 0x9) => {
                let digit = (self.v[x] & 0x0F) as u16;
                self.i = digit * 5;
            }
            (0xF, _, 0x3, 0x3) => {
                let val = self.v[x];
                let i = self.i as usize;

                self.memory[i] = val / 100;
                self.memory[i + 1] = (val / 10) % 10;
                self.memory[i + 2] = val % 10;
            }
            (0xF, _, 0x5, 0x5) => {
                let i = self.i as usize;
                for reg in 0..=x {
                    self.memory[i + reg] = self.v[reg];
                }
                self.i += (x as u16) + 1;
            }
            (0xF, _, 0x6, 0x5) => {
                let i = self.i as usize;
                for reg in 0..=x {
                    self.v[reg] = self.memory[i + reg];
                }
                self.i += (x as u16) + 1;
            }
            _ => panic!("unknown opcode : {:#06x}", opcode),
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    // SDL2
    let sdl_context = sdl2::init().unwrap();
    let video_subsystem = sdl_context.video().unwrap();

    let window = video_subsystem
        .window("CHIP8", 640, 320)
        .position_centered()
        .build()
        .unwrap();
    let mut canvas = window.into_canvas().build().unwrap();
    let mut event_pump = sdl_context.event_pump().unwrap();

    let audio_subsystem = sdl_context.audio()?;
    let desired_spec = AudioSpecDesired {
        freq: Some(44_100),
        channels: Some(1),
        samples: None,
    };
    let device = audio_subsystem.open_playback(None, &desired_spec, |spec| SquareWave {
        phase_inc: 440.0 / spec.freq as f32,
        phase: 0.0,
        volume: 0.10,
    })?;

    // Variables
    let mut args = std::env::args();
    let arg = args.nth(1).ok_or("usage: chip8 <rom path>")?;
    let mut cpu = Cpu::new();
    cpu.memory[0..FONTSET.len()].copy_from_slice(&FONTSET);
    cpu.load_rom(&arg.to_string())?;

    let mut rect = Rect::new(0, 0, 10, 10);
    let frame_duration = Duration::from_micros(1_000_000 / FPS);

    'running: loop {
        let frame_start = Instant::now();

        for event in event_pump.poll_iter() {
            match event {
                Event::Quit { .. }
                | Event::KeyDown {
                    keycode: Some(Keycode::Escape),
                    ..
                } => break 'running,
                _ => {}
            }
        }

        for i in 0..16 {
            let is_pressed = event_pump.keyboard_state().is_scancode_pressed(KEY_MAP[i]);
            cpu.keypad[i] = is_pressed;
        }

        // Run a fixed number of CHIP-8 CPU cycles per frame to control emulation speed.
        for _ in 0..CYCLES_PER_FRAME {
            let opcode = cpu.fetch();
            cpu.execute(opcode);
        }
        cpu.tick_timers();

        if cpu.sound_timer > 0 {
            device.resume();
        } else {
            device.pause();
        }

        canvas.set_draw_color(Color::RGB(0, 0, 0));
        canvas.clear();
        canvas.set_draw_color(Color::RGB(0, 255, 0));

        // Render CHIP-8 display once per frame.
        for (i, &pixel) in cpu.display.iter().enumerate() {
            if pixel {
                let x = (i % 64) as i32;
                let y = (i / 64) as i32;

                // Scale up each CHIP-8 pixel by 10x to fit the 640x320 window
                rect.x = x * 10;
                rect.y = y * 10;

                canvas.fill_rect(rect)?;
            }
        }

        canvas.present();

        // Cap the loop to ~60 FPS to avoid running at hundreds of FPS.
        let elapsed = frame_start.elapsed();
        if elapsed < frame_duration {
            thread::sleep(frame_duration - elapsed);
        }
    }
    Ok(())
}
