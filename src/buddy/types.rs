use serde::{Deserialize, Serialize};
use std::fmt;

/// The species of a companion creature.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Species {
    Duck,
    Cat,
    Dragon,
    Penguin,
    Robot,
    Fox,
    Owl,
    Bear,
    Bunny,
    Frog,
}

/// Rarity tier of a companion.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Rarity {
    Common,
    Uncommon,
    Rare,
    Epic,
    Legendary,
}

/// Stats that describe a companion's personality and behaviour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CompanionStats {
    pub energy: u8,
    pub happiness: u8,
    pub curiosity: u8,
    pub patience: u8,
}

/// Current behavioural state of a companion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum CompanionState {
    Idle,
    Thinking,
    Working,
    Celebrating,
    Sleeping,
    Confused,
}

/// Optional hat worn by a companion.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Hat {
    None,
    TopHat,
    Crown,
    Beret,
    Wizard,
    Party,
    Hard,
    Chef,
}

impl fmt::Display for Species {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Species::Duck => write!(f, "Duck"),
            Species::Cat => write!(f, "Cat"),
            Species::Dragon => write!(f, "Dragon"),
            Species::Penguin => write!(f, "Penguin"),
            Species::Robot => write!(f, "Robot"),
            Species::Fox => write!(f, "Fox"),
            Species::Owl => write!(f, "Owl"),
            Species::Bear => write!(f, "Bear"),
            Species::Bunny => write!(f, "Bunny"),
            Species::Frog => write!(f, "Frog"),
        }
    }
}

impl fmt::Display for Rarity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Rarity::Common => write!(f, "Common"),
            Rarity::Uncommon => write!(f, "Uncommon"),
            Rarity::Rare => write!(f, "Rare"),
            Rarity::Epic => write!(f, "Epic"),
            Rarity::Legendary => write!(f, "Legendary"),
        }
    }
}

impl fmt::Display for Hat {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Hat::None => write!(f, "None"),
            Hat::TopHat => write!(f, "Top Hat"),
            Hat::Crown => write!(f, "Crown"),
            Hat::Beret => write!(f, "Beret"),
            Hat::Wizard => write!(f, "Wizard"),
            Hat::Party => write!(f, "Party"),
            Hat::Hard => write!(f, "Hard Hat"),
            Hat::Chef => write!(f, "Chef"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_species_display() {
        assert_eq!(Species::Duck.to_string(), "Duck");
        assert_eq!(Species::Dragon.to_string(), "Dragon");
        assert_eq!(Species::Frog.to_string(), "Frog");
    }

    #[test]
    fn test_rarity_display() {
        assert_eq!(Rarity::Legendary.to_string(), "Legendary");
        assert_eq!(Rarity::Common.to_string(), "Common");
    }

    #[test]
    fn test_hat_display() {
        assert_eq!(Hat::TopHat.to_string(), "Top Hat");
        assert_eq!(Hat::None.to_string(), "None");
    }

    #[test]
    fn test_companion_stats_serde() {
        let stats = CompanionStats {
            energy: 80,
            happiness: 90,
            curiosity: 70,
            patience: 60,
        };
        let json = serde_json::to_string(&stats).unwrap();
        let back: CompanionStats = serde_json::from_str(&json).unwrap();
        assert_eq!(back, stats);
    }

    #[test]
    fn test_companion_state_variants() {
        let states = vec![
            CompanionState::Idle,
            CompanionState::Thinking,
            CompanionState::Working,
            CompanionState::Celebrating,
            CompanionState::Sleeping,
            CompanionState::Confused,
        ];
        for state in states {
            let json = serde_json::to_string(&state).unwrap();
            let back: CompanionState = serde_json::from_str(&json).unwrap();
            assert_eq!(back, state);
        }
    }
}
