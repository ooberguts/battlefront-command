use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub name: String,
    pub players: u32,
    pub min_players: u32,
    pub bots: u32,
    pub difficulty: u32,
    pub tickets: u32,
    pub spawn: u32,
    pub tps: u32,
    pub heroes: bool,
    pub friendly_fire: bool,
    pub choose_side: bool,
    pub shuffle: bool,
    pub maps: Vec<String>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            name: "Family LAN".to_owned(),
            players: 8,
            min_players: 1,
            bots: 16,
            difficulty: 1,
            tickets: 250,
            spawn: 5,
            tps: 30,
            heroes: false,
            friendly_fire: false,
            choose_side: true,
            shuffle: false,
            maps: ["hot1i", "tat2i", "end1a", "geo1r", "kas2c", "bes2a"]
                .into_iter()
                .map(str::to_owned)
                .collect(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Mission {
    pub id: &'static str,
    pub name: &'static str,
    pub era: &'static str,
    pub planet: &'static str,
}

// Mission codes in the SWBF 1.3 server readme, retained in the Steam release.
// https://steamcommunity.com/sharedfiles/filedetails/?id=2086127943
// The Steam release also includes both eras of the official Jabba's Palace add-on.
const MISSIONS: [Mission; 30] = [
    mission("bes1a", "Platforms", "GCW", "Bespin"),
    mission("bes1r", "Platforms", "CW", "Bespin"),
    mission("bes2a", "Cloud City", "GCW", "Bespin"),
    mission("bes2r", "Cloud City", "CW", "Bespin"),
    mission("end1a", "Bunker", "GCW", "Endor"),
    mission("geo1r", "Spire", "CW", "Geonosis"),
    mission("hot1i", "Echo Base", "GCW", "Hoth"),
    mission("kam1c", "Tipoca City", "CW", "Kamino"),
    mission("kas1i", "Islands", "GCW", "Kashyyyk"),
    mission("kas1c", "Islands", "CW", "Kashyyyk"),
    mission("kas2i", "Docks", "GCW", "Kashyyyk"),
    mission("kas2c", "Docks", "CW", "Kashyyyk"),
    mission("nab1i", "Plains", "GCW", "Naboo"),
    mission("nab1c", "Plains", "CW", "Naboo"),
    mission("nab2a", "Theed", "GCW", "Naboo"),
    mission("nab2c", "Theed", "CW", "Naboo"),
    mission("rhn1i", "Harbor", "GCW", "Rhen Var"),
    mission("rhn1r", "Harbor", "CW", "Rhen Var"),
    mission("rhn2a", "Citadel", "GCW", "Rhen Var"),
    mission("rhn2c", "Citadel", "CW", "Rhen Var"),
    mission("tat1i", "Dune Sea", "GCW", "Tatooine"),
    mission("tat1r", "Dune Sea", "CW", "Tatooine"),
    mission("tat2i", "Mos Eisley", "GCW", "Tatooine"),
    mission("tat2r", "Mos Eisley", "CW", "Tatooine"),
    mission("tat3a", "Jabba's Palace", "GCW", "Tatooine"),
    mission("tat3c", "Jabba's Palace", "CW", "Tatooine"),
    mission("yav1i", "Temple", "GCW", "Yavin IV"),
    mission("yav1c", "Temple", "CW", "Yavin IV"),
    mission("yav2i", "Arena", "GCW", "Yavin IV"),
    mission("yav2r", "Arena", "CW", "Yavin IV"),
];

const fn mission(
    id: &'static str,
    name: &'static str,
    era: &'static str,
    planet: &'static str,
) -> Mission {
    Mission {
        id,
        name,
        era,
        planet,
    }
}

pub fn catalog() -> Vec<Mission> {
    MISSIONS.to_vec()
}

fn check_range(label: &str, value: u32, min: u32, max: u32) -> Result<(), String> {
    if !(min..=max).contains(&value) {
        return Err(format!("{label} must be between {min} and {max}."));
    }
    Ok(())
}

fn validate(c: &Config) -> Result<(), String> {
    let name = c.name.trim();
    if name.is_empty() || name.len() > 32 {
        return Err("Server name must be between 1 and 32 characters.".to_owned());
    }
    if name.starts_with('-')
        || !name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, ' ' | '-' | '_'))
    {
        return Err("Use letters, numbers, spaces, underscores or hyphens in the server name. Start with a letter, number or underscore.".to_owned());
    }
    check_range("Player limit", c.players, 2, 32)?;
    check_range("Minimum players", c.min_players, 0, c.players)?;
    check_range("Bots per team", c.bots, 0, 32)?;
    check_range("AI difficulty", c.difficulty, 1, 3)?;
    check_range("Tickets per team", c.tickets, 1, 1000)?;
    check_range("Spawn invincibility", c.spawn, 0, 10)?;
    check_range("Ticks per second", c.tps, 20, 60)?;

    // The original dedicated server documentation specifies a 24-map rotation limit.
    if !(1..=24).contains(&c.maps.len()) {
        return Err("Select between 1 and 24 missions for the rotation.".to_owned());
    }
    for map in &c.maps {
        if !MISSIONS.iter().any(|mission| mission.id == map) {
            return Err(format!("Unknown mission ID: {map}"));
        }
    }
    Ok(())
}

// These are individual process arguments, never a shell or batch command.
// Dedicated mode and LAN mode are mandatory for every generated invocation.
pub fn args(c: &Config) -> Result<Vec<String>, String> {
    validate(c)?;

    let mut result = [
        "/win",
        "/norender",
        "/autonet",
        "dedicated",
        "/lan",
        "/resolution",
        "320",
        "240",
        "/nosound",
        "/noaim",
        "/throttle",
        "3072",
        "/gamename",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect::<Vec<_>>();
    result.push(c.name.trim().to_owned());
    for (flag, value) in [
        ("/playerlimit", c.players),
        ("/playercount", c.min_players),
        ("/bots", c.bots),
        ("/difficulty", c.difficulty),
        ("/tps", c.tps),
        ("/spawn", c.spawn),
    ] {
        result.extend([flag.to_owned(), value.to_string()]);
    }
    for (enabled, flag) in [
        (!c.friendly_fire, "/noteamdamage"),
        (c.heroes, "/heroes"),
        (c.choose_side, "/sideselect"),
        (c.shuffle, "/randomize"),
    ] {
        if enabled {
            result.push(flag.to_owned());
        }
    }

    // Each mission is followed by a pair of reinforcement ticket counts,
    // including both teams. Rotation order and repeated missions are supported.
    let tickets = c.tickets.to_string();
    for map in &c.maps {
        result.extend([map.clone(), tickets.clone(), tickets.clone()]);
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn family_defaults_are_lan_only_and_ready_to_play_together() {
        let c = Config::default();
        let args = args(&c).unwrap();
        assert!(
            args.windows(2)
                .any(|pair| pair == ["/autonet", "dedicated"])
        );
        assert!(args.iter().any(|arg| arg == "/lan"));
        assert!(args.iter().any(|arg| arg == "/sideselect"));
        assert!(args.iter().any(|arg| arg == "/noteamdamage"));
        assert!(!args.iter().any(|arg| arg == "/heroes"));
        assert!(!args.iter().any(|arg| arg == "/randomize"));
        assert!(
            args.windows(2)
                .any(|pair| pair == ["/gamename", "Family LAN"])
        );
    }

    #[test]
    fn arguments_preserve_rotation_and_boolean_settings() {
        let c = Config {
            maps: vec!["tat3c".to_owned(), "hot1i".to_owned(), "tat3c".to_owned()],
            tickets: 333,
            heroes: true,
            friendly_fire: true,
            choose_side: false,
            shuffle: true,
            spawn: 7,
            ..Config::default()
        };
        let args = args(&c).unwrap();
        assert!(args.iter().any(|arg| arg == "/heroes"));
        assert!(args.iter().any(|arg| arg == "/randomize"));
        assert!(!args.iter().any(|arg| arg == "/noteamdamage"));
        assert!(!args.iter().any(|arg| arg == "/sideselect"));
        assert!(args.windows(2).any(|pair| pair == ["/spawn", "7"]));
        assert_eq!(
            &args[args.len() - 9..],
            [
                "tat3c", "333", "333", "hot1i", "333", "333", "tat3c", "333", "333"
            ]
        );
    }

    #[test]
    fn invalid_settings_cannot_be_launched() {
        let defaults = Config::default();
        for c in [
            Config {
                name: "/autonet pc".to_owned(),
                ..defaults.clone()
            },
            Config {
                name: "-password".to_owned(),
                ..defaults.clone()
            },
            Config {
                players: 1,
                ..defaults.clone()
            },
            Config {
                min_players: 9,
                ..defaults.clone()
            },
            Config {
                bots: 33,
                ..defaults.clone()
            },
            Config {
                difficulty: 0,
                ..defaults.clone()
            },
            Config {
                tickets: 0,
                ..defaults.clone()
            },
            Config {
                spawn: 11,
                ..defaults.clone()
            },
            Config {
                tps: 61,
                ..defaults.clone()
            },
            Config {
                maps: vec![],
                ..defaults.clone()
            },
            Config {
                maps: vec!["hot1i".to_owned(); 25],
                ..defaults.clone()
            },
            Config {
                maps: vec!["hot1c".to_owned()],
                ..defaults.clone()
            },
            Config {
                maps: vec!["/nowait".to_owned()],
                ..defaults.clone()
            },
        ] {
            assert!(args(&c).is_err(), "Accepted invalid config {c:?}");
        }
    }

    #[test]
    fn every_stock_mission_is_unique_and_valid() {
        let catalog = catalog();
        assert_eq!(catalog.len(), 30);
        let ids: std::collections::HashSet<_> = catalog.iter().map(|mission| mission.id).collect();
        assert_eq!(ids.len(), 30);
        for mission in catalog {
            let c = Config {
                maps: vec![mission.id.to_owned()],
                ..Config::default()
            };
            assert!(args(&c).is_ok(), "Invalid mission {}", mission.id);
        }
    }

    #[test]
    fn missing_json_fields_get_family_defaults() {
        let c: Config = serde_json::from_str(r#"{"name":"Our Game"}"#).unwrap();
        assert_eq!(
            c,
            Config {
                name: "Our Game".to_owned(),
                ..Config::default()
            }
        );
    }
}
