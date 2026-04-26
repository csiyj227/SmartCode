use super::types::{CompanionState, Species};

/// Return ASCII art for the given species and state.
///
/// Each sprite is 3-5 lines of simple ASCII art.
/// Idle and Working variants are provided for every species;
/// other states fall back to the Idle sprite.
pub fn get_sprite(species: &Species, state: &CompanionState) -> &'static str {
    match (species, state) {
        // ---- Duck ----
        (Species::Duck, CompanionState::Working) => {
            "  __\n>(o )___\n  (._> /\n  `--'"
        }
        (Species::Duck, _) => {
            "  __\n>(o )___\n  (._>\n  `--'"
        }

        // ---- Cat ----
        (Species::Cat, CompanionState::Working) => {
            " /\\_/\\\n( o.o ) ~\n > ^ <\n (\")_(\")"
        }
        (Species::Cat, _) => {
            " /\\_/\\\n( o.o )\n > ^ <\n (\")_(\")"
        }

        // ---- Dragon ----
        (Species::Dragon, CompanionState::Working) => {
            " /^\\  /^\\\n< o  o  > ~*\n (  ~~  )\n  `-vv-'"
        }
        (Species::Dragon, _) => {
            " /^\\  /^\\\n< o  o  >\n (  ~~  )\n  `-vv-'"
        }

        // ---- Penguin ----
        (Species::Penguin, CompanionState::Working) => {
            "  .---.\n ( o>o ) /\n/(   )\\\n `---'"
        }
        (Species::Penguin, _) => {
            "  .---.\n ( o>o )\n/(   )\\\n `---'"
        }

        // ---- Robot ----
        (Species::Robot, CompanionState::Working) => {
            "  .[||].\n [ o  o ] *\n [ ==== ]\n `------'"
        }
        (Species::Robot, _) => {
            "  .[||].\n [ o  o ]\n [ ==== ]\n `------'"
        }

        // ---- Fox ----
        (Species::Fox, CompanionState::Working) => {
            " /\\ /\\\n( o.o ) ~\n (> < )\n  \\_/"
        }
        (Species::Fox, _) => {
            " /\\ /\\\n( o.o )\n (> < )\n  \\_/"
        }

        // ---- Owl ----
        (Species::Owl, CompanionState::Working) => {
            " /\\  /\\\n((o)(o)) !\n (  ><  )\n  `--'"
        }
        (Species::Owl, _) => {
            " /\\  /\\\n((o)(o))\n (  ><  )\n  `--'"
        }

        // ---- Bear ----
        (Species::Bear, CompanionState::Working) => {
            " (\\___/)\n ( o o ) /\n (  >  )\n  '---'"
        }
        (Species::Bear, _) => {
            " (\\___/)\n ( o o )\n (  >  )\n  '---'"
        }

        // ---- Bunny ----
        (Species::Bunny, CompanionState::Working) => {
            " (\\__/)\n ( o.o ) ~\n =(  )=\n (\")_(\")"
        }
        (Species::Bunny, _) => {
            " (\\__/)\n ( o.o )\n =(  )=\n (\")_(\")"
        }

        // ---- Frog ----
        (Species::Frog, CompanionState::Working) => {
            "  @..@\n (----) ~\n ( >__< )\n  ^  ^"
        }
        (Species::Frog, _) => {
            "  @..@\n (----)\n ( >__< )\n  ^  ^"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_all_species_have_idle_sprite() {
        let species_list = vec![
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
        for sp in species_list {
            let sprite = get_sprite(&sp, &CompanionState::Idle);
            assert!(!sprite.is_empty(), "Empty sprite for {:?} Idle", sp);
        }
    }

    #[test]
    fn test_working_sprite_differs_from_idle() {
        let idle = get_sprite(&Species::Duck, &CompanionState::Idle);
        let working = get_sprite(&Species::Duck, &CompanionState::Working);
        assert_ne!(idle, working);
    }

    #[test]
    fn test_fallback_states_use_idle() {
        // States other than Working should return the idle sprite.
        let idle = get_sprite(&Species::Cat, &CompanionState::Idle);
        let sleeping = get_sprite(&Species::Cat, &CompanionState::Sleeping);
        assert_eq!(idle, sleeping);
    }
}
