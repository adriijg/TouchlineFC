//! Motor puro de academia (cantera) de Touchline.
//!
//! IMPORTANTE (límite honesto): la academia NO genera futbolistas dentro del
//! motor de EA FC 25. Los canteranos generados aquí viven solo en Touchline
//! (base de datos local) hasta que se promocionan reutilizando un jugador ya
//! existente en el juego (agente libre / regen sincronizado), al que el bridge
//! transfiere al club y le edita nombre, OVR/POT, fecha de nacimiento,
//! posición y atributos. Este módulo no toca EA ni la base de datos: solo
//! genera hornadas deterministas, calcula progresión y valora canteranos.

use crate::engine::rng::Rng;

/// Canterano ficticio generado por la academia de Touchline.
#[derive(Debug, Clone, PartialEq)]
pub struct AcademyYouth {
    pub first_name: String,
    pub last_name: String,
    /// Fecha ISO `YYYY-MM-DD`, coherente con `age` y el año actual.
    pub birth_date: String,
    pub age: i64,
    /// Etiqueta corta de posición (POR, LD, DFC, ...).
    pub position: String,
    /// Id de posición de EA (preferredposition1).
    pub position_id: i64,
    pub nationality: String,
    /// Altura en cm.
    pub height: i64,
    /// Peso en kg.
    pub weight: i64,
    /// 1 = derecho, 2 = zurdo (misma codificación que el resto de Touchline).
    pub preferred_foot: i64,
    /// Filigranas 1-5.
    pub skill_moves: i64,
    /// Pie débil 1-5.
    pub weak_foot: i64,
    pub ovr: i64,
    pub pot: i64,
    /// Los 34 atributos de EA (clave, valor), en orden fijo.
    pub attributes: Vec<(String, i64)>,
    /// Rasgo descriptivo derivado de posición y atributos.
    pub trait_label: String,
}

/// Claves de atributo de EA, en el orden en que se emiten siempre.
const ATTRIBUTE_KEYS: [&str; 34] = [
    "crossing",
    "finishing",
    "headingaccuracy",
    "shortpassing",
    "volleys",
    "defensiveawareness",
    "standingtackle",
    "slidingtackle",
    "dribbling",
    "curve",
    "freekickaccuracy",
    "longpassing",
    "ballcontrol",
    "shotpower",
    "jumping",
    "stamina",
    "strength",
    "longshots",
    "acceleration",
    "sprintspeed",
    "agility",
    "reactions",
    "balance",
    "aggression",
    "composure",
    "interceptions",
    "positioning",
    "vision",
    "penalties",
    "gkdiving",
    "gkhandling",
    "gkkicking",
    "gkpositioning",
    "gkreflexes",
];

/// Posiciones de la hornada: (etiqueta, id EA). El mazo ponderado se baraja y
/// se recorre cíclicamente para que una hornada tenga posiciones variadas y
/// no salgan, por ejemplo, seis delanteros seguidos.
const POSITION_DECK: [(&str, i64); 15] = [
    ("POR", 0),
    ("LD", 3),
    ("DFC", 5),
    ("DFC", 5),
    ("LI", 7),
    ("MCD", 10),
    ("MD", 12),
    ("MC", 14),
    ("MC", 14),
    ("MI", 16),
    ("MCO", 18),
    ("ED", 23),
    ("DC", 25),
    ("DC", 25),
    ("EI", 27),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Group {
    Goalkeeper,
    CentreBack,
    FullBack,
    DefensiveMid,
    WideMid,
    CentreMid,
    AttackingMid,
    Winger,
    Striker,
}

fn group_of(position_id: i64) -> Group {
    match position_id {
        0 => Group::Goalkeeper,
        5 => Group::CentreBack,
        3 | 7 => Group::FullBack,
        10 => Group::DefensiveMid,
        12 | 16 => Group::WideMid,
        14 => Group::CentreMid,
        18 => Group::AttackingMid,
        23 | 27 => Group::Winger,
        _ => Group::Striker, // 25 (DC) y cualquier id inesperado
    }
}

/// Pools de nombres ficticios por nacionalidad: (nacionalidad, peso, nombres, apellidos).
/// Las combinaciones se sortean, así que los canteranos son inventados.
const NAME_POOLS: &[(&str, i64, &[&str], &[&str])] = &[
    (
        "España",
        30,
        &["Alejandro", "Hugo", "Mateo", "Lucas", "Daniel", "Pablo", "Álvaro", "Adrián", "Marcos", "Iván", "Rubén", "Sergio", "Raúl", "Óscar", "Nicolás", "Gonzalo"],
        &["García", "Martínez", "López", "Sánchez", "Pérez", "Gómez", "Fernández", "Ruiz", "Díaz", "Moreno", "Muñoz", "Álvarez", "Romero", "Navarro", "Torres", "Vázquez"],
    ),
    (
        "Argentina",
        7,
        &["Santiago", "Benjamín", "Thiago", "Lautaro", "Facundo", "Joaquín", "Tomás", "Valentín", "Ignacio", "Agustín", "Mateo", "Bruno"],
        &["González", "Rodríguez", "Fernández", "López", "Martínez", "Pérez", "Gómez", "Sánchez", "Romero", "Sosa", "Torres", "Álvarez"],
    ),
    (
        "Brasil",
        7,
        &["Gabriel", "Lucas", "Matheus", "Rafael", "Pedro", "Gustavo", "Felipe", "Vinícius", "Thiago", "Bruno", "Caio", "Enzo"],
        &["Silva", "Santos", "Oliveira", "Souza", "Pereira", "Costa", "Rodrigues", "Almeida", "Nascimento", "Lima", "Araújo", "Ferreira"],
    ),
    (
        "Francia",
        6,
        &["Lucas", "Hugo", "Louis", "Jules", "Nathan", "Ethan", "Raphaël", "Antoine", "Mathis", "Noah", "Théo", "Kylian"],
        &["Martin", "Bernard", "Dubois", "Thomas", "Robert", "Richard", "Petit", "Durand", "Leroy", "Moreau", "Simon", "Laurent"],
    ),
    (
        "Inglaterra",
        5,
        &["Oliver", "George", "Harry", "Jack", "Charlie", "Alfie", "Freddie", "Archie", "Theo", "Leo", "Oscar", "Arthur"],
        &["Smith", "Jones", "Taylor", "Brown", "Williams", "Wilson", "Johnson", "Davies", "Robinson", "Wright", "Thompson", "White"],
    ),
    (
        "Alemania",
        5,
        &["Lukas", "Finn", "Jonas", "Leon", "Paul", "Elias", "Noah", "Felix", "Maximilian", "Tim", "Jan", "Moritz"],
        &["Müller", "Schmidt", "Schneider", "Fischer", "Weber", "Meyer", "Wagner", "Becker", "Hoffmann", "Schulz", "Koch", "Bauer"],
    ),
    (
        "Italia",
        5,
        &["Alessandro", "Lorenzo", "Matteo", "Leonardo", "Francesco", "Gabriele", "Riccardo", "Tommaso", "Edoardo", "Federico", "Simone", "Davide"],
        &["Rossi", "Russo", "Ferrari", "Greco", "Marino", "Moretti", "Conti", "Gallo", "Bianchi", "Romano", "Colombo", "Ricci"],
    ),
    (
        "Portugal",
        5,
        &["João", "Francisco", "Afonso", "Tomás", "Duarte", "Miguel", "Rodrigo", "Martim", "Tiago", "Gonçalo", "Rafael", "Diogo"],
        &["Silva", "Santos", "Ferreira", "Pereira", "Oliveira", "Costa", "Rodrigues", "Martins", "Jesus", "Sousa", "Fernandes", "Gonçalves"],
    ),
    (
        "Países Bajos",
        4,
        &["Daan", "Sem", "Lucas", "Finn", "Milan", "Luuk", "Bram", "Jesse", "Thijs", "Sven", "Ruben", "Timo"],
        &["de Jong", "Jansen", "de Vries", "van den Berg", "van Dijk", "Bakker", "Janssen", "Visser", "Smit", "Meijer", "de Boer", "Mulder"],
    ),
    (
        "Nigeria",
        4,
        &["Chinedu", "Emeka", "Tunde", "Segun", "Ibrahim", "Victor", "Samuel", "David", "Michael", "Peter", "Daniel", "Joshua"],
        &["Okafor", "Adeyemi", "Okonkwo", "Balogun", "Eze", "Onyema", "Adebayo", "Nwosu", "Obi", "Yusuf", "Ibrahim", "Osei"],
    ),
    (
        "Senegal",
        3,
        &["Mamadou", "Ibrahima", "Cheikh", "Moussa", "Ousmane", "Abdoulaye", "Sadio", "Ismaïla", "Pape", "Modou", "Aliou", "Babacar"],
        &["Diallo", "Ndiaye", "Fall", "Sarr", "Diop", "Ba", "Gueye", "Faye", "Seck", "Diagne", "Mbaye", "Sow"],
    ),
    (
        "Marruecos",
        3,
        &["Youssef", "Omar", "Adam", "Amine", "Mehdi", "Karim", "Sofiane", "Ilyas", "Rayan", "Anas", "Bilal", "Hamza"],
        &["Benali", "El Amrani", "Haddad", "Berrada", "Tazi", "Alaoui", "Bennis", "Chraïbi", "Idrissi", "Fassi", "Benjelloun", "Ouazzani"],
    ),
    (
        "Croacia",
        3,
        &["Luka", "Ivan", "Marko", "Petar", "Josip", "Ante", "Filip", "Mateo", "Dominik", "Karlo", "Bruno", "Leon"],
        &["Horvat", "Kovačević", "Babić", "Marić", "Jurić", "Novak", "Kovačić", "Vuković", "Knežević", "Marković", "Petrović", "Matić"],
    ),
    (
        "Uruguay",
        3,
        &["Santiago", "Mateo", "Benjamín", "Thiago", "Lautaro", "Facundo", "Joaquín", "Tomás", "Valentín", "Ignacio", "Agustín", "Bruno"],
        &["Rodríguez", "González", "Pérez", "Martínez", "García", "Silva", "López", "Fernández", "Gómez", "Sánchez", "Romero", "Torres"],
    ),
    (
        "Colombia",
        3,
        &["Santiago", "Mateo", "Samuel", "Sebastián", "Alejandro", "Daniel", "Nicolás", "Andrés", "Juan", "David", "Miguel", "Felipe"],
        &["Rodríguez", "Martínez", "García", "López", "González", "Hernández", "Pérez", "Sánchez", "Ramírez", "Torres", "Flores", "Rivera"],
    ),
    (
        "Japón",
        2,
        &["Haruto", "Sota", "Yuto", "Hinata", "Riku", "Kaito", "Ren", "Sora", "Yuki", "Daiki", "Sho", "Takumi"],
        &["Sato", "Suzuki", "Takahashi", "Tanaka", "Watanabe", "Ito", "Yamamoto", "Nakamura", "Kobayashi", "Kato", "Yoshida", "Yamada"],
    ),
    (
        "Corea del Sur",
        2,
        &["Min-jun", "Seo-jun", "Do-yun", "Ye-jun", "Si-woo", "Ha-jun", "Ji-ho", "Jun-seo", "Hyun-woo", "Tae-yang", "Dong-hyun", "Sung-min"],
        &["Kim", "Lee", "Park", "Choi", "Jung", "Kang", "Cho", "Yoon", "Jang", "Lim", "Han", "Shin"],
    ),
    (
        "Bélgica",
        2,
        &["Lucas", "Louis", "Arthur", "Jules", "Noah", "Adam", "Gabriel", "Raphaël", "Liam", "Ethan", "Victor", "Hugo"],
        &["Peeters", "Janssens", "Maes", "Jacobs", "Mertens", "Willems", "Claes", "Goossens", "Wouters", "De Smet", "Vermeulen", "Pauwels"],
    ),
    (
        "Dinamarca",
        2,
        &["William", "Noah", "Oscar", "Lucas", "Malthe", "Victor", "Oliver", "Emil", "Magnus", "Frederik", "Mikkel", "Jonas"],
        &["Nielsen", "Jensen", "Hansen", "Pedersen", "Andersen", "Christensen", "Larsen", "Sørensen", "Rasmussen", "Jørgensen", "Petersen", "Madsen"],
    ),
];

fn pick<'a>(rng: &mut Rng, items: &[&'a str]) -> &'a str {
    items[rng.below(items.len() as i64) as usize]
}

/// Desplazamiento típico de un atributo respecto al OVR según la posición.
/// Así un DC remata cerca de su OVR y defiende muy por debajo, un DFC al
/// revés, y los atributos de portero de un jugador de campo quedan bajos.
fn attribute_offset(group: Group, key: &str) -> i64 {
    use Group::*;
    // Base por familia de atributo.
    let base = match key {
        "acceleration" | "sprintspeed" => match group {
            Goalkeeper => -18,
            CentreBack => -8,
            FullBack => 6,
            DefensiveMid => -6,
            WideMid => 5,
            CentreMid => -4,
            AttackingMid => 0,
            Winger => 8,
            Striker => 4,
        },
        "finishing" | "shotpower" | "longshots" | "volleys" | "penalties" => match group {
            Goalkeeper => -30,
            CentreBack => -22,
            FullBack => -16,
            DefensiveMid => -14,
            WideMid => -8,
            CentreMid => -8,
            AttackingMid => -2,
            Winger => 0,
            Striker => 5,
        },
        "crossing" | "shortpassing" | "longpassing" | "curve" | "freekickaccuracy" | "vision" => {
            match group {
                Goalkeeper => -12,
                CentreBack => -6,
                FullBack => 0,
                DefensiveMid => 2,
                WideMid => 3,
                CentreMid => 4,
                AttackingMid => 5,
                Winger => 2,
                Striker => -6,
            }
        }
        "dribbling" | "ballcontrol" | "agility" | "balance" => match group {
            Goalkeeper => -25,
            CentreBack => -14,
            FullBack => 0,
            DefensiveMid => -4,
            WideMid => 3,
            CentreMid => 2,
            AttackingMid => 5,
            Winger => 6,
            Striker => 2,
        },
        "defensiveawareness" | "standingtackle" | "slidingtackle" | "interceptions"
        | "headingaccuracy" => match group {
            Goalkeeper => -20,
            CentreBack => 4,
            FullBack => 0,
            DefensiveMid => 3,
            WideMid => -8,
            CentreMid => -4,
            AttackingMid => -18,
            Winger => -20,
            Striker => -22,
        },
        "jumping" | "stamina" | "strength" | "aggression" => match group {
            Goalkeeper => -2,
            CentreBack => 4,
            FullBack => -2,
            DefensiveMid => 2,
            WideMid => -2,
            CentreMid => 0,
            AttackingMid => -6,
            Winger => -6,
            Striker => -2,
        },
        "reactions" | "positioning" | "composure" => match group {
            Goalkeeper => 0,
            CentreBack => -2,
            FullBack => -4,
            DefensiveMid => 0,
            WideMid => -2,
            CentreMid => 2,
            AttackingMid => 2,
            Winger => 0,
            Striker => 2,
        },
        // Atributos de portero.
        _ => match group {
            Goalkeeper => 2,
            _ => -45,
        },
    };

    // Ajustes finos por atributo concreto.
    let tweak = match (group, key) {
        (CentreBack, "headingaccuracy") => 6,
        (Striker, "headingaccuracy") => 2,
        (Winger, "headingaccuracy") => -6,
        (FullBack | WideMid | Winger, "crossing") => 5,
        (CentreBack | Striker, "crossing") => -8,
        (Striker, "finishing") => 4,
        (Winger, "finishing") => 2,
        (AttackingMid, "finishing") => 1,
        (AttackingMid, "vision") => 4,
        (CentreMid, "vision") => 3,
        (FullBack | WideMid | CentreMid, "stamina") => 5,
        (CentreBack | Striker | DefensiveMid, "strength") => 4,
        (Winger | AttackingMid, "strength") => -4,
        (CentreBack, "jumping") => 4,
        (Goalkeeper, "jumping") => 2,
        (Striker | AttackingMid, "penalties") => 2,
        (AttackingMid | Winger, "freekickaccuracy") => 2,
        (DefensiveMid | CentreBack, "interceptions") => 4,
        (Striker, "positioning") => 3,
        (AttackingMid | CentreBack, "positioning") => 2,
        (DefensiveMid | CentreBack, "aggression") => 3,
        (AttackingMid | CentreMid, "composure") => 2,
        (Goalkeeper, "gkkicking") => -4,
        (Goalkeeper, "reactions") => 2,
        (Goalkeeper, "shortpassing") => -6,
        _ => 0,
    };
    base + tweak
}

fn attr_value(attributes: &[(String, i64)], key: &str) -> i64 {
    attributes
        .iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| *v)
        .unwrap_or(0)
}

/// Rasgo descriptivo: se elige el candidato cuyo atributo clave más sobresale
/// sobre el OVR del canterano, para que el rasgo refleje su perfil real.
fn trait_label(group: Group, preferred_foot: i64, height: i64, ovr: i64, attrs: &[(String, i64)]) -> String {
    let left = preferred_foot == 2;
    // (excedente sobre el OVR, etiqueta)
    let mut candidates: Vec<(i64, &str)> = Vec::new();
    let mut push = |key: &str, label: &'static str| {
        candidates.push((attr_value(attrs, key) - ovr, label));
    };
    match group {
        Group::Goalkeeper => {
            push("gkreflexes", "Reflejos felinos bajo palos");
            push("gkpositioning", "Portero sobrio y bien colocado");
            push("gkkicking", "Portero que inicia el juego con los pies");
            if height >= 192 {
                candidates.push((4, "Portero dominante por arriba"));
            }
        }
        Group::CentreBack => {
            push("headingaccuracy", "Central dominante por arriba");
            push("sprintspeed", "Central rápido al corte");
            push("strength", "Central contundente en el duelo");
            push("shortpassing", "Central con salida de balón");
            push("defensiveawareness", "Central fiable en la marca");
        }
        Group::FullBack => {
            push("stamina", "Lateral de largo recorrido");
            push("crossing", "Lateral que pone centros medidos");
            push("standingtackle", "Lateral sólido en defensa");
            if left {
                candidates.push((attr_value(attrs, "sprintspeed") - ovr + 1, "Zurdo con llegada por banda"));
            }
        }
        Group::DefensiveMid => {
            push("interceptions", "Pivote que lee el juego");
            push("strength", "Pivote de contención");
            push("shortpassing", "Pivote que ordena la salida");
            push("stamina", "Motor del centro del campo");
        }
        Group::WideMid => {
            push("stamina", "Interior de banda incansable");
            push("crossing", "Medio que pone centros medidos");
            push("dribbling", "Medio encarador por banda");
            if left {
                candidates.push((attr_value(attrs, "dribbling") - ovr + 1, "Zurdo con desborde"));
            }
        }
        Group::CentreMid => {
            push("stamina", "Motor del centro del campo");
            push("vision", "Organizador con visión");
            push("dribbling", "Interior que rompe líneas conduciendo");
            push("longpassing", "Mediocentro de pase largo preciso");
        }
        Group::AttackingMid => {
            push("vision", "Mediapunta con último pase");
            push("dribbling", "Mediapunta encarador entre líneas");
            push("longshots", "Mediapunta con disparo lejano");
            push("freekickaccuracy", "Especialista a balón parado");
        }
        Group::Winger => {
            push("sprintspeed", "Extremo eléctrico por banda");
            push("crossing", "Extremo que pone centros medidos");
            push("dribbling", "Extremo encarador en el uno contra uno");
            if left {
                candidates.push((attr_value(attrs, "dribbling") - ovr + 2, "Zurdo con desborde"));
            }
        }
        Group::Striker => {
            push("finishing", "Delantero con olfato de gol");
            push("sprintspeed", "Delantero que ataca el espacio");
            push("strength", "Delantero que juega de espaldas");
            if height >= 188 {
                candidates.push((attr_value(attrs, "headingaccuracy") - ovr + 1, "Delantero referencia por arriba"));
            }
        }
    }
    candidates
        .into_iter()
        .max_by_key(|(surplus, _)| *surplus)
        .map(|(_, label)| label.to_string())
        .unwrap_or_else(|| "Canterano en formación".to_string())
}

/// Genera una hornada determinista de canteranos de 15-17 años.
///
/// OVR típico de cantera 48-66 y POT 68-92 con distribución realista (media
/// ~76, pocos cracks por encima de 85). Misma semilla => misma hornada.
pub fn generate_intake(seed: u64, current_year: i64, count: i64) -> Vec<AcademyYouth> {
    if count <= 0 {
        return Vec::new();
    }
    let mut rng = Rng::new(seed ^ 0xACAD_E57A_0000_0001);
    let total_weight: i64 = NAME_POOLS.iter().map(|(_, w, _, _)| *w).sum();

    // Mazo de posiciones barajado; se rebaraja al agotarse.
    let mut deck: Vec<(&str, i64)> = POSITION_DECK.to_vec();
    rng.shuffle(&mut deck);
    let mut deck_idx = 0usize;

    let mut intake = Vec::with_capacity(count as usize);
    for _ in 0..count {
        if deck_idx >= deck.len() {
            rng.shuffle(&mut deck);
            deck_idx = 0;
        }
        let (position, position_id) = deck[deck_idx];
        deck_idx += 1;
        let group = group_of(position_id);

        // Edad 15-17 (16 es la más frecuente).
        let age_roll = rng.next_f64();
        let age = if age_roll < 0.30 {
            15
        } else if age_roll < 0.70 {
            16
        } else {
            17
        };

        // POT: normal media 76, sd 5.5 => pocos cracks (>85 ~5%).
        let pot = (76.0 + 5.5 * rng.normal()).round() as i64;
        let pot = pot.clamp(68, 92);

        // OVR: por debajo del POT según la edad (cuanto más joven, más lejos).
        let gap_mean = match age {
            15 => 22.0,
            16 => 19.0,
            _ => 16.0,
        };
        let gap = (gap_mean + 4.0 * rng.normal()).round() as i64;
        let ovr = (pot - gap.max(6)).clamp(48, 66).min(pot - 2);

        // Nacionalidad y nombre ficticio.
        let mut roll = rng.below(total_weight);
        let mut pool = &NAME_POOLS[0];
        for candidate in NAME_POOLS {
            if roll < candidate.1 {
                pool = candidate;
                break;
            }
            roll -= candidate.1;
        }
        let nationality = pool.0.to_string();
        let first_name = pick(&mut rng, pool.2).to_string();
        let last_name = pick(&mut rng, pool.3).to_string();

        // Fecha de nacimiento ISO coherente con edad y año actual.
        let birth_year = current_year - age;
        let birth_month = 1 + rng.below(12);
        let birth_day = 1 + rng.below(28);
        let birth_date = format!("{birth_year:04}-{birth_month:02}-{birth_day:02}");

        // Físico según posición y edad (aún están creciendo).
        let height_mean = match group {
            Group::Goalkeeper => 188.0,
            Group::CentreBack => 186.0,
            Group::Striker => 183.0,
            Group::DefensiveMid => 182.0,
            Group::CentreMid => 178.0,
            Group::WideMid => 177.0,
            Group::FullBack | Group::AttackingMid => 176.0,
            Group::Winger => 175.0,
        } - ((17 - age) * 2) as f64;
        let height = ((height_mean + 5.0 * rng.normal()).round() as i64).clamp(160, 202);
        let bmi = 21.0 + 2.5 * rng.next_f64();
        let height_m = height as f64 / 100.0;
        let weight = ((height_m * height_m * bmi).round() as i64).clamp(50, 95);

        // Pie preferido: los de banda izquierda tienden a ser zurdos.
        let left_prob = match position_id {
            7 | 16 | 27 => 0.70,
            3 | 12 | 23 => 0.15,
            _ => 0.25,
        };
        let preferred_foot = if rng.bernoulli(left_prob) { 2 } else { 1 };

        // Filigranas y pie débil según perfil.
        let skill_base = match group {
            Group::Winger | Group::AttackingMid => 3,
            Group::WideMid | Group::Striker | Group::CentreMid => 2,
            _ => 1,
        };
        let skill_moves = (skill_base + rng.below(3)).clamp(1, 5);
        let weak_foot = (2 + rng.below(4)).clamp(1, 5);

        // Atributos coherentes con posición y OVR.
        let attributes: Vec<(String, i64)> = ATTRIBUTE_KEYS
            .iter()
            .map(|key| {
                let noise = rng.below(13) - 6; // -6..=+6
                let value = (ovr + attribute_offset(group, key) + noise).clamp(15, 95);
                (key.to_string(), value)
            })
            .collect();

        let trait_text = trait_label(group, preferred_foot, height, ovr, &attributes);

        intake.push(AcademyYouth {
            first_name,
            last_name,
            birth_date,
            age,
            position: position.to_string(),
            position_id,
            nationality,
            height,
            weight,
            preferred_foot,
            skill_moves,
            weak_foot,
            ovr,
            pot,
            attributes,
            trait_label: trait_text,
        });
    }
    intake
}

/// Progresión de un canterano tras `days` días en la academia.
///
/// Crece hacia su POT según la edad (15-19 rápido, 20-21 lento, 22+ casi
/// nulo), en proporción a los días transcurridos. Sin crecimiento si han
/// pasado menos de 28 días; nunca supera el POT ni baja. Determinista.
pub fn progress_youth(ovr: i64, pot: i64, age: i64, days: i64, seed: u64) -> (i64, String) {
    if ovr >= pot {
        return (
            ovr,
            "Ha alcanzado su techo estimado: ya no se espera más crecimiento.".to_string(),
        );
    }
    if days < 28 {
        return (
            ovr,
            "Sin tiempo suficiente para valorar su progresión todavía.".to_string(),
        );
    }

    // Fracción del margen restante que tiende a cerrar en un año, por edad.
    let yearly_rate = match age {
        ..=14 => 0.15,
        15 => 0.16,
        16 => 0.18,
        17 => 0.17,
        18 => 0.15,
        19 => 0.12,
        20 => 0.07,
        21 => 0.045,
        _ => 0.012,
    };

    // Variación individual determinista (0.7x-1.3x): unos explotan antes.
    let mut rng = Rng::new(seed ^ 0xACAD_9A07_0000_0002);
    let jitter = 0.7 + 0.6 * rng.next_f64();

    let years = days as f64 / 365.0;
    let gap = (pot - ovr) as f64;
    let expected = gap * (1.0 - (-yearly_rate * years * jitter).exp());
    let delta = (expected.round() as i64).clamp(0, pot - ovr);
    let new_ovr = ovr + delta;

    let note = if delta >= 4 {
        "Explosión en su desarrollo: llama a la puerta del primer equipo."
    } else if delta >= 2 {
        "Salto notable: el cuerpo técnico destaca su evolución."
    } else if delta == 1 {
        "Progresa a buen ritmo en la cantera."
    } else if age >= 22 {
        "Su margen de mejora es ya muy reducido."
    } else {
        "Progresión lenta: sigue trabajando sin dar el salto todavía."
    };
    (new_ovr, note.to_string())
}

/// Valoración del entrenador: nota A-E y recomendación en español.
///
/// Tiene en cuenta la edad: un POT alto a los 21 con OVR bajo ya no es
/// alcanzable entero, así que se valora sobre un techo realista.
pub fn coach_assessment(ovr: i64, pot: i64, age: i64) -> (String, String) {
    // Techo realista según la edad: a partir de los 20 ya no cerrará todo el margen.
    let reachable = match age {
        ..=19 => 1.0,
        20 => 0.55,
        21 => 0.38,
        _ => 0.18,
    };
    let effective_pot = ovr as f64 + (pot - ovr).max(0) as f64 * reachable;

    let grade = if effective_pot >= 86.0 || (effective_pot >= 84.0 && age <= 17) {
        "A"
    } else if effective_pot >= 80.0 || (effective_pot >= 78.0 && age <= 16) {
        "B"
    } else if effective_pot >= 74.0 {
        "C"
    } else if effective_pot >= 70.0 {
        "D"
    } else {
        "E"
    };

    let recommendation = if effective_pot >= 84.0 {
        "Proyección de primer equipo"
    } else if age >= 19 && ovr >= 66 && effective_pot >= 74.0 {
        "Valorar cesión al filial"
    } else if effective_pot >= 70.0 || age <= 16 {
        "Seguir en cantera"
    } else {
        "Difícil que llegue"
    };

    (grade.to_string(), recommendation.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mean(values: &[i64]) -> f64 {
        values.iter().sum::<i64>() as f64 / values.len() as f64
    }

    #[test]
    fn intake_is_deterministic() {
        let a = generate_intake(42, 2026, 14);
        let b = generate_intake(42, 2026, 14);
        assert_eq!(a, b);
        let c = generate_intake(43, 2026, 14);
        assert_ne!(a, c);
        assert!(generate_intake(42, 2026, 0).is_empty());
    }

    #[test]
    fn intake_ranges_are_realistic() {
        let mut pots = Vec::new();
        let mut cracks = 0;
        for seed in 0..200_u64 {
            for youth in generate_intake(seed, 2026, 14) {
                assert!((15..=17).contains(&youth.age), "edad {}", youth.age);
                assert!((48..=66).contains(&youth.ovr), "ovr {}", youth.ovr);
                assert!((68..=92).contains(&youth.pot), "pot {}", youth.pot);
                assert!(youth.ovr < youth.pot);
                assert!((160..=202).contains(&youth.height));
                assert!((50..=95).contains(&youth.weight));
                assert!(matches!(youth.preferred_foot, 1 | 2));
                assert!((1..=5).contains(&youth.skill_moves));
                assert!((1..=5).contains(&youth.weak_foot));
                assert!(!youth.first_name.is_empty() && !youth.last_name.is_empty());
                assert!(!youth.trait_label.is_empty());
                // birth_date ISO coherente con edad y año actual.
                let year: i64 = youth.birth_date[0..4].parse().unwrap();
                assert_eq!(year, 2026 - youth.age);
                assert_eq!(youth.birth_date.len(), 10);
                pots.push(youth.pot);
                if youth.pot > 85 {
                    cracks += 1;
                }
            }
        }
        // Distribución realista: media en torno a 76 y pocos cracks.
        let pot_mean = mean(&pots);
        assert!((74.0..78.0).contains(&pot_mean), "media POT {pot_mean}");
        let crack_share = cracks as f64 / pots.len() as f64;
        assert!(crack_share < 0.12, "demasiados cracks: {crack_share}");
    }

    #[test]
    fn intake_positions_are_varied() {
        let intake = generate_intake(7, 2026, 14);
        let mut positions: Vec<i64> = intake.iter().map(|y| y.position_id).collect();
        positions.sort_unstable();
        positions.dedup();
        assert!(positions.len() >= 10, "posiciones distintas: {positions:?}");
        for youth in &intake {
            assert!(POSITION_DECK.iter().any(|(label, id)| *label == youth.position && *id == youth.position_id));
        }
    }

    #[test]
    fn attributes_are_complete_and_coherent() {
        let mut strikers = Vec::new();
        let mut centre_backs = Vec::new();
        let mut goalkeepers = Vec::new();
        let mut wingers = Vec::new();
        for seed in 0..300_u64 {
            for youth in generate_intake(seed, 2026, 14) {
                // Los 34 atributos de EA, en orden fijo y en rango.
                assert_eq!(youth.attributes.len(), ATTRIBUTE_KEYS.len());
                for ((key, value), expected) in youth.attributes.iter().zip(ATTRIBUTE_KEYS.iter()) {
                    assert_eq!(key, expected);
                    assert!((15..=95).contains(value), "{key}={value}");
                }
                match youth.position_id {
                    25 => strikers.push(youth),
                    5 => centre_backs.push(youth),
                    0 => goalkeepers.push(youth),
                    23 | 27 => wingers.push(youth),
                    _ => {}
                }
            }
        }
        let avg = |group: &[AcademyYouth], key: &str| {
            mean(&group.iter().map(|y| attr_value(&y.attributes, key)).collect::<Vec<_>>())
        };
        // Un DC remata mucho mejor de lo que defiende; un DFC, al revés.
        assert!(avg(&strikers, "finishing") > avg(&strikers, "standingtackle") + 15.0);
        assert!(avg(&centre_backs, "defensiveawareness") > avg(&centre_backs, "finishing") + 15.0);
        assert!(avg(&centre_backs, "headingaccuracy") > avg(&wingers, "headingaccuracy") + 8.0);
        // El portero para; el jugador de campo no tiene atributos de portero.
        assert!(avg(&goalkeepers, "gkreflexes") > avg(&goalkeepers, "finishing") + 20.0);
        assert!(avg(&strikers, "gkreflexes") < 35.0);
        // Los extremos son más rápidos que los centrales.
        assert!(avg(&wingers, "sprintspeed") > avg(&centre_backs, "sprintspeed") + 8.0);
        // Atributos clave cerca del OVR medio de cada grupo.
        let striker_ovr = mean(&strikers.iter().map(|y| y.ovr).collect::<Vec<_>>());
        assert!((avg(&strikers, "finishing") - striker_ovr).abs() < 12.0);
    }

    #[test]
    fn progress_is_bounded_and_needs_time() {
        // Sin días suficientes no crece.
        for days in [0, 7, 27] {
            let (ovr, _) = progress_youth(55, 85, 16, days, 1);
            assert_eq!(ovr, 55);
        }
        // Nunca supera el POT ni baja, con cualquier edad/días/semilla.
        for seed in 0..200_u64 {
            for age in [15, 17, 19, 21, 24] {
                let (ovr, note) = progress_youth(60, 72, age, 365 * 3, seed);
                assert!((60..=72).contains(&ovr), "ovr {ovr} edad {age}");
                assert!(!note.is_empty());
            }
        }
        // En el techo no crece.
        assert_eq!(progress_youth(80, 80, 17, 365, 5).0, 80);
        // Determinista.
        assert_eq!(progress_youth(55, 85, 16, 180, 9), progress_youth(55, 85, 16, 180, 9));
    }

    #[test]
    fn young_players_grow_faster_than_old_ones() {
        let growth = |age: i64| {
            (0..200_u64)
                .map(|seed| progress_youth(55, 85, age, 365, seed).0 - 55)
                .sum::<i64>() as f64
                / 200.0
        };
        let young = growth(16);
        let mid = growth(20);
        let old = growth(23);
        assert!(young > 3.0, "crecimiento a los 16: {young}");
        assert!(young > mid && mid > old, "16:{young} 20:{mid} 23:{old}");
        assert!(old < 1.0, "crecimiento a los 23: {old}");
        // Más días, más crecimiento (de media).
        let half_year = (0..200_u64)
            .map(|seed| progress_youth(55, 85, 16, 182, seed).0 - 55)
            .sum::<i64>() as f64
            / 200.0;
        assert!(young > half_year && half_year > 0.0);
    }

    #[test]
    fn coach_assessment_grades_and_recommendations() {
        assert_eq!(coach_assessment(62, 90, 16).0, "A");
        assert_eq!(coach_assessment(62, 90, 16).1, "Proyección de primer equipo");
        assert_eq!(coach_assessment(55, 68, 17).0, "E");
        // Un POT alto a los 22 con OVR bajo ya no es alcanzable: no es un A.
        assert_ne!(coach_assessment(58, 88, 22).0, "A");
        assert_eq!(coach_assessment(58, 68, 20).1, "Difícil que llegue");
        assert_eq!(coach_assessment(70, 78, 19).1, "Valorar cesión al filial");
        assert_eq!(coach_assessment(54, 76, 16).1, "Seguir en cantera");
        for age in 15..=23 {
            let (grade, recommendation) = coach_assessment(58, 80, age);
            assert!(matches!(grade.as_str(), "A" | "B" | "C" | "D" | "E"));
            assert!(!recommendation.is_empty());
        }
    }
}
