pub mod companion;
pub mod sprites;
pub mod types;

use companion::Companion;
use types::{CompanionState, Species, Rarity};

/// Generate a companion from a user-id string by hashing it to a numeric seed.
pub fn companion_from_user_id(user_id: &str) -> Companion {
    let seed = simple_hash(user_id);
    Companion::generate(seed)
}

/// A simple non-cryptographic string hash producing a u64 seed.
/// Uses the djb2 algorithm.
fn simple_hash(s: &str) -> u64 {
    let mut hash: u64 = 5381;
    for byte in s.bytes() {
        hash = hash.wrapping_mul(33).wrapping_add(byte as u64);
    }
    hash
}

/// Return a short summary of a companion suitable for a status bar.
pub fn status_bar_text(companion: &Companion) -> String {
    let state_icon = match companion.state {
        CompanionState::Idle => ".",
        CompanionState::Thinking => "?",
        CompanionState::Working => "*",
        CompanionState::Celebrating => "!",
        CompanionState::Sleeping => "z",
        CompanionState::Confused => "~",
    };
    format!(
        "[{} Lv.{} {}]",
        companion.name(),
        companion.level(),
        state_icon
    )
}

/// Describe the species and rarity in a human-friendly sentence.
pub fn describe_companion(species: &Species, rarity: &Rarity) -> String {
    let rarity_adj = match rarity {
        Rarity::Common => "a common",
        Rarity::Uncommon => "an uncommon",
        Rarity::Rare => "a rare",
        Rarity::Epic => "an epic",
        Rarity::Legendary => "a legendary",
    };
    format!("You have {} {}!", rarity_adj, species)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_simple_hash_deterministic() {
        assert_eq!(simple_hash("hello"), simple_hash("hello"));
    }

    #[test]
    fn test_simple_hash_different_inputs() {
        assert_ne!(simple_hash("hello"), simple_hash("world"));
    }

    #[test]
    fn test_companion_from_user_id_deterministic() {
        let c1 = companion_from_user_id("user-42");
        let c2 = companion_from_user_id("user-42");
        assert_eq!(c1.name(), c2.name());
        assert_eq!(c1.species(), c2.species());
    }

    #[test]
    fn test_status_bar_text_idle() {
        let c = Companion::generate(0);
        let text = status_bar_text(&c);
        assert!(text.starts_with('['));
        assert!(text.ends_with(']'));
        assert!(text.contains("Lv.1"));
    }

    #[test]
    fn test_status_bar_text_working() {
        let mut c = Companion::generate(0);
        c.on_tool_use();
        let text = status_bar_text(&c);
        assert!(text.contains('*'));
    }

    #[test]
    fn test_describe_companion_common() {
        let desc = describe_companion(&Species::Duck, &Rarity::Common);
        assert_eq!(desc, "You have a common Duck!");
    }

    #[test]
    fn test_describe_companion_legendary() {
        let desc = describe_companion(&Species::Dragon, &Rarity::Legendary);
        assert_eq!(desc, "You have a legendary Dragon!");
    }

    #[test]
    fn test_describe_companion_uncommon() {
        let desc = describe_companion(&Species::Cat, &Rarity::Uncommon);
        assert!(desc.starts_with("You have an uncommon"));
    }
}
