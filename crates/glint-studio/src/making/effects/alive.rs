//! All that can live on a window.

pub mod lights;
pub mod sky;
#[cfg(test)]
mod tests;
pub mod water;
pub mod wings;

use super::living::Alive;
use lights::{AURORA, FIREFLIES, FIRELIGHT, LANTERNS};
use sky::{BALLOONS, BIRDS, CLOUDS, WORLDS};
use std::sync::LazyLock;
use water::{AQUARIUM, JELLYFISH};
use wings::{BUTTERFLIES, PLANES, TRAIN};

/// Each of them, in the order in which they are shown.
pub static ALIVE: LazyLock<Vec<Alive>> = LazyLock::new(|| {
    vec![
        FIREFLIES.clone(),
        AQUARIUM.clone(),
        CLOUDS.clone(),
        BUTTERFLIES.clone(),
        AURORA.clone(),
        BALLOONS.clone(),
        JELLYFISH.clone(),
        WORLDS.clone(),
        LANTERNS.clone(),
        FIRELIGHT.clone(),
        PLANES.clone(),
        BIRDS.clone(),
        TRAIN.clone(),
    ]
});
