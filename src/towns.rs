//! The town a station is in, read off its name, for saying "in Paris at" and
//! naming a trip after where it went.

/// Words that say which station of a town it is: the town is what stands
/// before the first of them.
const WHICH: [&str; 56] = [
    "gare",
    "hbf",
    "hb",
    "hauptbahnhof",
    "centraal",
    "central",
    "centrale",
    "cs",
    "hs",
    "st",
    "saint",
    "est",
    "nord",
    "sud",
    "ouest",
    "midi",
    "zuid",
    "noord",
    "süd",
    "west",
    "ost",
    "ostbahnhof",
    "südkreuz",
    "gesundbrunnen",
    "messe",
    "flughafen",
    "airport",
    "montparnasse",
    "austerlitz",
    "bercy",
    "europe",
    "flandres",
    "part",
    "perrache",
    "ville",
    "tgv",
    "sbb",
    "bad",
    "termini",
    "sants",
    "puerta",
    "chamartin",
    "stazione",
    "bf",
    "c",
    "h",
    "s",
    "hl.n",
    "hlavní",
    "centralna",
    "santa",
    "san",
    "porta",
    "guillemins",
    "cornavin",
    "altona",
];

/// Stations known by their own name alone.
const ALONE: [(&str, &str); 7] = [
    ("st pancras", "London"),
    ("gare du nord", "Paris"),
    ("gare de l'est", "Paris"),
    ("gare de lyon", "Paris"),
    ("gare d'austerlitz", "Paris"),
    ("gare montparnasse", "Paris"),
    ("gare saint-lazare", "Paris"),
];

/// "Paris" from "Paris Gare du Nord", "Frankfurt" from "Frankfurt (Main)
/// Hbf", "Avignon" as it is.
pub fn of_station(name: &str) -> String {
    let plain = name.replace('’', "'").to_lowercase();
    if let Some((_, town)) = ALONE.iter().find(|(own, _)| plain.starts_with(own)) {
        return (*town).to_string();
    }
    // London names its stations as no rule could tell.
    if plain.starts_with("london ") {
        return "London".to_string();
    }
    let before_note = name.split(" (").next().unwrap_or(name);
    let mut town = Vec::new();
    for word in before_note.split(' ') {
        // "Bruxelles-Midi": the part after the hyphen may be the telling one.
        let (head, tail) = word.split_once('-').unwrap_or((word, ""));
        let tells = |w: &str| WHICH.contains(&w.trim_end_matches('.').to_lowercase().as_str());
        if !town.is_empty() && tells(head) {
            break;
        }
        if tells(tail) {
            town.push(head);
            break;
        }
        town.push(word);
    }
    town.join(" ")
}
