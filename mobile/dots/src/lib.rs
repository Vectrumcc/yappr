//! Lets the screens call `yappr-dots`. WebAssembly only knows numbers, so
//! colours and levels go into `input` and the dots come out of `output`.

use std::cell::RefCell;
use yappr_dots::{Colours, Scene, Small, flat, flat_small};

const COLOURS: usize = 15;
const LEVELS: usize = 64;

thread_local! {
    static INPUT: RefCell<[f32; COLOURS + LEVELS]> = const { RefCell::new([0.; COLOURS + LEVELS]) };
    static OUTPUT: RefCell<Vec<f32>> = const { RefCell::new(Vec::new()) };
}

/// Fifteen numbers for the colours, then up to 64 levels.
#[unsafe(no_mangle)]
pub extern "C" fn input() -> *mut f32 {
    INPUT.with_borrow_mut(|i| i.as_mut_ptr())
}

fn draw(levels: usize, dots: impl FnOnce(&[f32; COLOURS], &[f32]) -> Vec<f32>) -> *const f32 {
    INPUT.with_borrow(|input| {
        let (colours, heard) = input.split_at(COLOURS);
        let mut own = [0.; COLOURS];
        own.copy_from_slice(colours);
        let dots = dots(&own, &heard[..levels.min(LEVELS)]);
        OUTPUT.with_borrow_mut(|output| {
            *output = dots;
            output.as_ptr()
        })
    })
}

/// 57 by 13 dots with five numbers each.
#[unsafe(no_mangle)]
pub extern "C" fn large(scene: i32, frame: f32, part: f32, levels: usize) -> *const f32 {
    draw(levels, |colours, levels| {
        flat(
            Scene::from_number(scene),
            frame,
            part,
            levels,
            &Colours::from_flat(colours),
        )
    })
}

/// 9 by 5 radii.
#[unsafe(no_mangle)]
pub extern "C" fn small(state: i32, frame: f32, part: f32, levels: usize) -> *const f32 {
    draw(levels, |_, levels| {
        flat_small(Small::from_number(state), frame, part, levels)
    })
}
