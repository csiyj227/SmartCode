use super::sprites::get_sprite;
use super::types::{CompanionState, CompanionStats, Hat, Rarity, Species};

/// XP required to reach a given level: 100 * level^2.
fn xp_for_level(level: u32) -> u64 {
    100 * (level as u64) * (level as u64)
}

/// A companion creature that accompanies the user.
#[derive(Debug, Clone)]
pub struct Companion {
    pub name: String,
    pub species: Species,
    pub rarity: Rarity,
    pub stats: CompanionStats,
    pub hat: Hat,
    pub state: CompanionState,
    pub xp: u64,
    pub level: u32,
}

impl Companion {
    /// Deterministically generate a companion from a numeric seed.
    pub fn generate(seed: u64) -> Self {
        let species_list = [
            Species::Duck,
            Species::Cat,
            Species::Dragon,
            Species::Penguin,
            Species::Robot,
            Species::Fox,
            Species::Owl,
            Species::Bear,
            Species::Bunny,
            Species::Frog,
        ];
        let rarity_list = [
            Rarity::Common,
            Rarity::Uncommon,
            Rarity::Rare,
            Rarity::Epic,
            Rarity::Legendary,
        ];
        let hat_list = [
            Hat::None,
            Hat::TopHat,
            Hat::Crown,
            Hat::Beret,
            Hat::Wizard,
            Hat::Party,
            Hat::Hard,
            Hat::Chef,
        ];
        let name_parts = [
            "Pip", "Blip", "Nox", "Zap", "Fizz", "Gus", "Dot", "Rex", "Wiz", "Boo",
        ];

        // Simple deterministic mixing using the seed.
        let a = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let b = a.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let c = b.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let d = c.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);

        let species = species_list[(a >> 33) as usize % species_list.len()].clone();
        let rarity = rarity_list[(b >> 33) as usize % rarity_list.len()].clone();
        let hat = hat_list[(c >> 33) as usize % hat_list.len()].clone();
        let name_idx = (d >> 33) as usize % name_parts.len();
        let name = format!("{}{}", name_parts[name_idx], seed % 100);

        let energy = 50u8.wrapping_add((a & 0x3F) as u8);
        let happiness = 50u8.wrapping_add((b & 0x3F) as u8);
        let curiosity = 50u8.wrapping_add((c & 0x3F) as u8);
        let patience = 50u8.wrapping_add((d & 0x3F) as u8);

        Companion {
            name,
            species,
            rarity,
            stats: CompanionStats {
                energy,
                happiness,
                curiosity,
                patience,
            },
            hat,
            state: CompanionState::Idle,
            xp: 0,
            level: 1,
        }
    }

    /// The companion's name.
    pub fn name(&self) -> &str {
        &self.name
    }

    /// The companion's species.
    pub fn species(&self) -> &Species {
        &self.species
    }

    /// The companion's rarity.
    pub fn rarity(&self) -> &Rarity {
        &self.rarity
    }

    /// Current level.
    pub fn level(&self) -> u32 {
        self.level
    }

    /// Add XP and level up if the threshold is reached.
    pub fn add_xp(&mut self, amount: u64) {
        self.xp += amount;
        while self.xp >= xp_for_level(self.level + 1) {
            self.level += 1;
        }
    }

    /// Transition to a new behavioural state.
    pub fn set_state(&mut self, state: CompanionState) {
        self.state = state;
    }

    /// Get the ASCII art sprite for the current species and state.
    pub fn sprite(&self) -> &'static str {
        get_sprite(&self.species, &self.state)
    }

    /// A one-line status string, e.g. "Pip42 the Duck (Lv.3, Rare)".
    pub fn status_text(&self) -> String {
        format!(
            "{} the {} (Lv.{}, {})",
            self.name, self.species, self.level, self.rarity
        )
    }

    /// Called when a query starts: companion enters Thinking state.
    pub fn on_query_start(&mut self) {
        self.set_state(CompanionState::Thinking);
    }

    /// Called when a query finishes.
    /// On success: Celebrating + 10 XP.  On failure: Confused + 2 XP.
    pub fn on_query_complete(&mut self, success: bool) {
        if success {
            self.set_state(CompanionState::Celebrating);
            self.add_xp(10);
        } else {
            self.set_state(CompanionState::Confused);
            self.add_xp(2);
        }
    }

    /// Called when a tool is being used.
    pub fn on_tool_use(&mut self) {
        self.set_state(CompanionState::Working);
    }

    /// Called when there is nothing happening.
    /// If energy < 30 the companion sleeps; otherwise idles.
    pub fn on_idle(&mut self) {
        if self.stats.energy < 30 {
            self.set_state(CompanionState::Sleeping);
        } else {
            self.set_state(CompanionState::Idle);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_generate_deterministic() {
        let c1 = Companion::generate(42);
        let c2 = Companion::generate(42);
        assert_eq!(c1.name, c2.name);
        assert_eq!(c1.species, c2.species);
        assert_eq!(c1.rarity, c2.rarity);
    }

    #[test]
    fn test_generate_different_seeds_differ() {
        let c1 = Companion::generate(1);
        let c2 = Companion::generate(999);
        // Very unlikely to be identical across all fields.
        let same = c1.name == c2.name
            && c1.species == c2.species
            && c1.rarity == c2.rarity
            && c1.hat == c2.hat;
        assert!(!same, "different seeds should produce different companions");
    }

    #[test]
    fn test_add_xp_and_level_up() {
        let mut c = Companion::generate(10);
        assert_eq!(c.level(), 1);
        c.add_xp(400); // xp_for_level(2) = 400
        assert_eq!(c.level(), 2);
    }

    #[test]
    fn test_status_text() {
        let c = Companion::generate(7);
        let text = c.status_text();
        assert!(text.contains("Lv.1"));
        assert!(text.contains("the"));
    }

    #[test]
    fn test_on_query_start_sets_thinking() {
        let mut c = Companion::generate(0);
        c.on_query_start();
        assert_eq!(c.state, CompanionState::Thinking);
    }

    #[test]
    fn test_on_query_complete_success() {
        let mut c = Companion::generate(0);
        c.on_query_complete(true);
        assert_eq!(c.state, CompanionState::Celebrating);
        assert!(c.xp >= 10);
    }

    #[test]
    fn test_on_query_complete_failure() {
        let mut c = Companion::generate(0);
        c.on_query_complete(false);
        assert_eq!(c.state, CompanionState::Confused);
        assert!(c.xp >= 2);
    }

    #[test]
    fn test_on_tool_use_sets_working() {
        let mut c = Companion::generate(0);
        c.on_tool_use();
        assert_eq!(c.state, CompanionState::Working);
    }

    #[test]
    fn test_on_idle_sleeping_when_low_energy() {
        let mut c = Companion::generate(0);
        c.stats.energy = 10;
        c.on_idle();
        assert_eq!(c.state, CompanionState::Sleeping);
    }

    #[test]
    fn test_on_idle_when_enough_energy() {
        let mut c = Companion::generate(0);
        c.stats.energy = 80;
        c.on_idle();
        assert_eq!(c.state, CompanionState::Idle);
    }

    #[test]
    fn test_sprite_returns_nonempty() {
        let c = Companion::generate(5);
        assert!(!c.sprite().is_empty());
    }
}
