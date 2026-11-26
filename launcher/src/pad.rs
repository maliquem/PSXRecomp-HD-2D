//! Gamepad input. GPUI does not read controllers, so SDL3 (the same library and
//! button naming the games use) runs only its gamepad subsystem on its own
//! thread and sends navigation inputs; the UI turns them into the same Actions
//! the keyboard dispatches.

use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use sdl3_sys::events::*;
use sdl3_sys::gamepad::*;
use sdl3_sys::hints::{SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, SDL_SetHint};
use sdl3_sys::init::{SDL_INIT_GAMEPAD, SDL_Init};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Nav {
    Up,
    Down,
    Left,
    Right,
    Confirm,
    Back,
    TabPrev,
    TabNext,
}

const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_EVERY: Duration = Duration::from_millis(110);
/// Stick deflection that counts as a d-pad press (about 50%), with hysteresis.
const STICK_ON: i16 = 16000;
const STICK_OFF: i16 = 9000;

/// Starts the SDL gamepad thread. If SDL cannot start, the channel just stays
/// silent and the launcher works with keyboard and mouse.
pub fn start() -> UnboundedReceiver<Nav> {
    let (tx, rx) = unbounded();
    std::thread::Builder::new()
        .name("gamepad".into())
        .spawn(move || run(tx))
        .expect("spawning the gamepad thread");
    rx
}

fn button_input(button: i32) -> Option<Nav> {
    Some(match SDL_GamepadButton(button) {
        SDL_GAMEPAD_BUTTON_DPAD_UP => Nav::Up,
        SDL_GAMEPAD_BUTTON_DPAD_DOWN => Nav::Down,
        SDL_GAMEPAD_BUTTON_DPAD_LEFT => Nav::Left,
        SDL_GAMEPAD_BUTTON_DPAD_RIGHT => Nav::Right,
        SDL_GAMEPAD_BUTTON_SOUTH | SDL_GAMEPAD_BUTTON_START => Nav::Confirm,
        SDL_GAMEPAD_BUTTON_EAST | SDL_GAMEPAD_BUTTON_BACK => Nav::Back,
        SDL_GAMEPAD_BUTTON_LEFT_SHOULDER => Nav::TabPrev,
        SDL_GAMEPAD_BUTTON_RIGHT_SHOULDER => Nav::TabNext,
        _ => return None,
    })
}

fn is_direction(input: Nav) -> bool {
    matches!(input, Nav::Up | Nav::Down | Nav::Left | Nav::Right)
}

fn run(tx: UnboundedSender<Nav>) {
    // SAFETY: SDL is initialized, pumped and used only on this thread.
    unsafe {
        // The launcher window is not an SDL window, so SDL must not drop
        // input for "being in the background"; the UI checks focus itself.
        SDL_SetHint(SDL_HINT_JOYSTICK_ALLOW_BACKGROUND_EVENTS, c"1".as_ptr());
        if !SDL_Init(SDL_INIT_GAMEPAD) {
            return;
        }
    }
    // Held direction (from d-pad or stick) and when it repeats next.
    let mut held: Option<(Nav, Instant)> = None;
    let mut stick: Option<Nav> = None;
    loop {
        let timeout = match held {
            Some((_, at)) => at.saturating_duration_since(Instant::now()).as_millis().min(1000) as i32,
            None => 1000,
        };
        let mut event = std::mem::MaybeUninit::<SDL_Event>::zeroed();
        // SAFETY: SDL writes a whole SDL_Event when it returns true, and only
        // then is it read.
        let got = unsafe { SDL_WaitEventTimeout(event.as_mut_ptr(), timeout) };
        if got && !handle(unsafe { event.assume_init() }, &tx, &mut held, &mut stick) {
            return;
        }
        // Checked after every wake-up, not only on timeouts: a stick that keeps
        // sending small axis changes must not hold back the repeat.
        if let Some((input, at)) = held {
            if Instant::now() >= at {
                if tx.unbounded_send(input).is_err() {
                    return;
                }
                held = Some((input, Instant::now() + REPEAT_EVERY));
            }
        }
    }
}

/// Turns one SDL event into navigation; false once the UI side is gone.
fn handle(event: SDL_Event, tx: &UnboundedSender<Nav>, held: &mut Option<(Nav, Instant)>, stick: &mut Option<Nav>) -> bool {
    // SAFETY: the union member read matches the event type checked.
    let kind = SDL_EventType(unsafe { event.r#type });
    let send = |input: Nav, held: &mut Option<(Nav, Instant)>| {
        if is_direction(input) {
            *held = Some((input, Instant::now() + REPEAT_DELAY));
        }
        tx.unbounded_send(input).is_ok()
    };
    match kind {
        SDL_EVENT_GAMEPAD_ADDED => {
            // SAFETY: gdevice is the member for device events.
            unsafe { SDL_OpenGamepad(event.gdevice.which) };
            true
        }
        SDL_EVENT_GAMEPAD_REMOVED => {
            // SAFETY: as above; a null gamepad (never opened) is skipped.
            unsafe {
                let pad = SDL_GetGamepadFromID(event.gdevice.which);
                if !pad.is_null() {
                    SDL_CloseGamepad(pad);
                }
            }
            true
        }
        SDL_EVENT_GAMEPAD_BUTTON_DOWN => {
            let button = unsafe { event.gbutton.button } as i32;
            match button_input(button) {
                Some(input) => send(input, held),
                None => true,
            }
        }
        SDL_EVENT_GAMEPAD_BUTTON_UP => {
            let button = unsafe { event.gbutton.button } as i32;
            if held.is_some_and(|(h, _)| Some(h) == button_input(button)) {
                *held = None;
            }
            true
        }
        SDL_EVENT_GAMEPAD_AXIS_MOTION => {
            let (axis, value) = unsafe { (SDL_GamepadAxis(event.gaxis.axis as i32), event.gaxis.value) };
            let dir = match axis {
                SDL_GAMEPAD_AXIS_LEFTX => Some((Nav::Left, Nav::Right)),
                SDL_GAMEPAD_AXIS_LEFTY => Some((Nav::Up, Nav::Down)),
                _ => None,
            };
            match dir {
                Some((neg, pos)) => {
                    let now = if value <= -STICK_ON {
                        Some(neg)
                    } else if value >= STICK_ON {
                        Some(pos)
                    } else if value.abs() < STICK_OFF {
                        None
                    } else {
                        stick.filter(|s| *s == neg || *s == pos)
                    };
                    let on_this_axis = stick.is_some_and(|s| s == neg || s == pos);
                    if now != *stick && (now.is_some() || on_this_axis) {
                        *stick = now;
                        match now {
                            Some(input) => send(input, held),
                            None => {
                                *held = None;
                                true
                            }
                        }
                    } else {
                        true
                    }
                }
                None => true,
            }
        }
        _ => true,
    }
}
