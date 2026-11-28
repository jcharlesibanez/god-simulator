//! Technology: techniques × materials × needs.
//!
//! There is no tech tree. A **technique** is a way of working things:
//! knapping stone, firing clay, lashing a point to a shaft, taming a beast,
//! smelting, writing… An **invention** is one technique applied to particular
//! materials the culture can reach, to answer whatever need presses on it
//! hardest. Its effects come from the materials' properties: a keener stone
//! makes better blades, a wood that floats makes rafts, a docile and strong
//! beast pulls ploughs, a metal that melts at 300 °C can be cast long before
//! one that melts at 1500 °C.
//!
//! What a culture can do is summed up as **capabilities** ([`Cap`]): edge,
//! fire heat, farming, seafaring, records and so on. They feed back into the
//! simulation (food, reach, war, growth) and decide which techniques open up
//! next: smelting needs a fire hot enough for some ore the culture can reach,
//! not "the Bronze Age". So two isolated cultures with different stones,
//! plants, beasts and problems invent different things in different orders,
//! and can grow highly capable along quite different paths.
//!
//! Many needs have **rival routes**: metal or hard ceramics for tools,
//! framed ships or outrigger canoes for the ocean, writing or knotted cords
//! for records, mills, clockwork or bred beasts for power, and so on. Each
//! route is gated by what the land offers, and a culture invested in one
//! route is slower to take up its rivals ([`Technique::rivals`]; how much
//! slower depends on the culture's curiosity). So isolated peoples don't just
//! reach the same place at different speeds: they can end up somewhere else.

use crate::materials::{Material, Materials, PlantKind, Source};
use serde::{Deserialize, Serialize};

/// What a culture can do, summarised.
// Rust: `#[repr(usize)]` makes each variant's number its index, so `cap as usize` indexes the Caps array.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(usize)]
pub enum Cap {
    /// Quality of cutting tools (stone ~0.3–0.6, worked metal up to ~1.2).
    Edge,
    Hunt,
    Gather,
    Fish,
    /// Farming beyond the crops themselves (irrigation, ploughs, mills…).
    Farm,
    /// Herding beyond the beasts themselves.
    Herd,
    /// Best crop they sow (its quality, 0–1).
    Crop,
    /// Best beast they keep (its quality, 0–1).
    Beast,
    /// Keeping food through lean times.
    Store,
    /// Degrees of cold they can live with beyond their nature (°C).
    Warmth,
    /// Getting water to dry land.
    Water,
    /// Building: how big their towns can grow.
    Shelter,
    /// Longest sea crossing, in regions.
    Boat,
    /// Moving people and goods over land.
    Haul,
    /// Hottest fire they can make (°C).
    Heat,
    Arms,
    Guard,
    /// Writing and record-keeping.
    Records,
    Heal,
    /// Power beyond muscle (mills, engines, current).
    Power,
    /// Making things in quantity.
    Craft,
    /// Fine and prized goods.
    Prestige,
}

pub const CAPS: usize = 22;

impl Cap {
    pub const ALL: [Cap; CAPS] = [
        Cap::Edge,
        Cap::Hunt,
        Cap::Gather,
        Cap::Fish,
        Cap::Farm,
        Cap::Herd,
        Cap::Crop,
        Cap::Beast,
        Cap::Store,
        Cap::Warmth,
        Cap::Water,
        Cap::Shelter,
        Cap::Boat,
        Cap::Haul,
        Cap::Heat,
        Cap::Arms,
        Cap::Guard,
        Cap::Records,
        Cap::Heal,
        Cap::Power,
        Cap::Craft,
        Cap::Prestige,
    ];

    /// Capabilities set by the single best invention (tools, fire, boats, the
    /// best crop). All the others add up across techniques.
    pub fn is_max(self) -> bool {
        matches!(self, Cap::Edge | Cap::Heat | Cap::Boat | Cap::Crop | Cap::Beast)
    }

    /// A typical size of this capability, so gains in different units compare.
    pub fn scale(self) -> f32 {
        match self {
            Cap::Heat => 400.0,
            Cap::Warmth => 8.0,
            Cap::Boat => 3.0,
            _ => 0.5,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Cap::Edge => "Tools",
            Cap::Hunt => "Hunting",
            Cap::Gather => "Gathering",
            Cap::Fish => "Fishing",
            Cap::Farm => "Farming craft",
            Cap::Herd => "Herding craft",
            Cap::Crop => "Crops",
            Cap::Beast => "Herds",
            Cap::Store => "Food stores",
            Cap::Warmth => "Warmth",
            Cap::Water => "Water works",
            Cap::Shelter => "Building",
            Cap::Boat => "Seafaring",
            Cap::Haul => "Transport",
            Cap::Heat => "Fire",
            Cap::Arms => "Weapons",
            Cap::Guard => "Defences",
            Cap::Records => "Records",
            Cap::Heal => "Medicine",
            Cap::Power => "Power",
            Cap::Craft => "Industry",
            Cap::Prestige => "Fine goods",
        }
    }
}

/// A culture's capabilities.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Caps(pub [f32; CAPS]);

impl Caps {
    #[inline]
    pub fn get(&self, c: Cap) -> f32 {
        self.0[c as usize]
    }
}

/// What presses on a culture, and so what it tries to solve.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[repr(usize)]
pub enum Need {
    Hunger,
    Cold,
    Drought,
    Storage,
    Shelter,
    Travel,
    War,
    Order,
    Sickness,
    Labour,
    /// Curiosity, craft for its own sake, and prized things.
    Wonder,
}

pub const NEEDS: usize = 11;

impl Need {
    pub const ALL: [Need; NEEDS] = [
        Need::Hunger,
        Need::Cold,
        Need::Drought,
        Need::Storage,
        Need::Shelter,
        Need::Travel,
        Need::War,
        Need::Order,
        Need::Sickness,
        Need::Labour,
        Need::Wonder,
    ];

    pub fn phrase(self) -> &'static str {
        match self {
            Need::Hunger => "more food",
            Need::Cold => "warmth against the cold",
            Need::Drought => "water in a dry land",
            Need::Storage => "food that lasts through lean seasons",
            Need::Shelter => "better homes",
            Need::Travel => "ways to travel farther",
            Need::War => "strength against their enemies",
            Need::Order => "keeping order and records among many people",
            Need::Sickness => "relief from sickness",
            Need::Labour => "easing heavy work",
            Need::Wonder => "curiosity and fine things",
        }
    }

    /// How much each capability answers this need.
    pub fn weight(self, c: Cap) -> f32 {
        use Cap::*;
        // Rust: `use Cap::*` inside the function brings the variants into scope, so they can be written bare.
        match (self, c) {
            (Need::Hunger, Hunt | Gather | Fish | Farm | Herd | Crop | Beast) => 1.0,
            (Need::Hunger, Store | Water) => 0.4,
            (Need::Cold, Warmth) => 1.0,
            (Need::Cold, Shelter) => 0.5,
            (Need::Cold, Heat) => 0.3,
            (Need::Drought, Water) => 1.0,
            (Need::Drought, Store | Farm) => 0.4,
            (Need::Storage, Store) => 1.0,
            (Need::Storage, Crop | Beast) => 0.4,
            (Need::Shelter, Shelter) => 1.0,
            (Need::Shelter, Warmth) => 0.3,
            (Need::Travel, Boat | Haul) => 1.0,
            (Need::War, Arms | Guard) => 1.0,
            (Need::War, Edge | Haul) => 0.4,
            (Need::Order, Records) => 1.0,
            (Need::Order, Haul) => 0.4,
            (Need::Sickness, Heal) => 1.0,
            (Need::Sickness, Water) => 0.3,
            (Need::Labour, Power | Craft) => 1.0,
            (Need::Labour, Farm | Edge | Haul | Heat) => 0.5,
            (Need::Wonder, Prestige | Heat | Craft | Edge | Records) => 0.8,
            (Need::Wonder, _) => 0.3,
            _ => 0.0,
        }
    }
}

/// Ways of working things. See [`Technique::gloss`] for what each is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[repr(u8)]
pub enum Technique {
    Knap,
    Carve,
    Kindle,
    Lash,
    Spring,
    Sew,
    Weave,
    Float,
    Preserve,
    Pottery,
    Plant,
    Tame,
    Raise,
    Kiln,
    Hammer,
    Smelt,
    Bellows,
    Char,
    Forge,
    Alloy,
    Cast,
    Irrigate,
    Plough,
    Wheel,
    Ride,
    Sail,
    Hull,
    Mortar,
    Mark,
    Glass,
    Lens,
    Remedy,
    Mill,
    Print,
    Arm,
    Armour,
    Fortify,
    Engine,
    Current,
    Refine,
    Fly,
    // Rival routes (added later; new variants go at the end so saved names and
    // bit positions of the older ones stay the same).
    Clockwork,
    Breed,
    Cell,
    Outrigger,
    HideBoat,
    Sledge,
    Balloon,
    Knot,
    Signal,
    Pigeon,
    Ceramic,
    Terrace,
    Pond,
    Orchard,
    Mudbrick,
    Torsion,
    Incendiary,
}

/// How many rival groups there are (see [`Technique::group`]).
pub const GROUPS: usize = 10;

/// How many techniques there are. Known techniques are kept as bits of a u64, so at most 64.
pub const TECHS: usize = 58;

impl Technique {
    pub const ALL: [Technique; TECHS] = [
        Technique::Knap,
        Technique::Carve,
        Technique::Kindle,
        Technique::Lash,
        Technique::Spring,
        Technique::Sew,
        Technique::Weave,
        Technique::Float,
        Technique::Preserve,
        Technique::Pottery,
        Technique::Plant,
        Technique::Tame,
        Technique::Raise,
        Technique::Kiln,
        Technique::Hammer,
        Technique::Smelt,
        Technique::Bellows,
        Technique::Char,
        Technique::Forge,
        Technique::Alloy,
        Technique::Cast,
        Technique::Irrigate,
        Technique::Plough,
        Technique::Wheel,
        Technique::Ride,
        Technique::Sail,
        Technique::Hull,
        Technique::Mortar,
        Technique::Mark,
        Technique::Glass,
        Technique::Lens,
        Technique::Remedy,
        Technique::Mill,
        Technique::Print,
        Technique::Arm,
        Technique::Armour,
        Technique::Fortify,
        Technique::Engine,
        Technique::Current,
        Technique::Refine,
        Technique::Fly,
        Technique::Clockwork,
        Technique::Breed,
        Technique::Cell,
        Technique::Outrigger,
        Technique::HideBoat,
        Technique::Sledge,
        Technique::Balloon,
        Technique::Knot,
        Technique::Signal,
        Technique::Pigeon,
        Technique::Ceramic,
        Technique::Terrace,
        Technique::Pond,
        Technique::Orchard,
        Technique::Mudbrick,
        Technique::Torsion,
        Technique::Incendiary,
    ];

    /// The bit for this technique in a culture's set of known techniques.
    #[inline]
    pub fn bit(self) -> u64 {
        1u64 << (self as u8)
    }

    /// Short name of the craft, e.g. "knapping".
    pub fn name(self) -> &'static str {
        use Technique::*;
        match self {
            Knap => "knapping",
            Carve => "carving",
            Kindle => "fire-making",
            Lash => "hafting",
            Spring => "the bow",
            Sew => "sewing",
            Weave => "weaving",
            Float => "rafts and boats",
            Preserve => "curing food",
            Pottery => "pottery",
            Plant => "farming",
            Tame => "taming beasts",
            Raise => "building",
            Kiln => "kilns",
            Hammer => "metal-beating",
            Smelt => "smelting",
            Bellows => "forced draught",
            Char => "charring fuel",
            Forge => "forging",
            Alloy => "alloys",
            Cast => "casting",
            Irrigate => "irrigation",
            Plough => "the plough",
            Wheel => "the wheel",
            Ride => "riding",
            Sail => "sails",
            Hull => "ship-building",
            Mortar => "mortar",
            Mark => "writing",
            Glass => "glass-making",
            Lens => "lenses",
            Remedy => "medicine",
            Mill => "mills",
            Print => "printing",
            Arm => "weapon-making",
            Armour => "armour",
            Fortify => "fortification",
            Engine => "engines",
            Current => "electric current",
            Refine => "chemistry",
            Fly => "flight",
            Clockwork => "clockwork",
            Breed => "beast-breeding",
            Cell => "galvanic cells",
            Outrigger => "voyaging canoes",
            HideBoat => "hide boats",
            Sledge => "sledges",
            Balloon => "balloons",
            Knot => "knotted cords",
            Signal => "signal towers",
            Pigeon => "messenger birds",
            Ceramic => "hard ceramics",
            Terrace => "terracing",
            Pond => "fish-ponds",
            Orchard => "orchards",
            Mudbrick => "mudbrick",
            Torsion => "torsion engines",
            Incendiary => "fire weapons",
        }
    }

    /// What the craft is, in plain words (for descriptions and prompts).
    pub fn gloss(self) -> &'static str {
        use Technique::*;
        match self {
            Knap => "striking stone so it flakes into cutting edges and points",
            Carve => "cutting and scraping wood, bone or soft stone into tools",
            Kindle => "making and keeping fire, for warmth and cooking",
            Lash => "binding a sharp point to a shaft with cord",
            Spring => "a springy stave and a cord that hurl a dart",
            Sew => "piercing and stitching hides into clothing",
            Weave => "twisting fibres into cord, nets, baskets and cloth",
            Float => "rafts and boats of light materials",
            Preserve => "drying, smoking or salting food so it keeps",
            Pottery => "shaping wet clay and firing it into vessels",
            Plant => "sowing and tending a food plant",
            Tame => "taming and keeping a beast",
            Raise => "building lasting houses",
            Kiln => "closed ovens that make fire far hotter",
            Hammer => "beating pure metal cold into shape",
            Smelt => "freeing metal from rock with fire and fuel",
            Bellows => "blowing air into fires to make them hotter",
            Char => "half-burning fuel into a cleaner, hotter fuel",
            Forge => "hammering hot metal into tough tools",
            Alloy => "melting two metals together into a better one",
            Cast => "pouring molten metal into moulds",
            Irrigate => "digging channels to bring water to fields",
            Plough => "a blade dragged by a beast to turn the soil",
            Wheel => "wheels and axles for carts and for shaping pots",
            Ride => "riding a strong beast",
            Sail => "cloth sails that catch the wind",
            Hull => "large framed ships for the open sea",
            Mortar => "burnt rock that sets into a binding paste",
            Mark => "marks that record words and numbers",
            Glass => "melting clear sand or stone into glass",
            Lens => "grinding clear material to bend light",
            Remedy => "brewing potent plants and minerals into remedies",
            Mill => "wheels turned by water or wind to do work",
            Print => "pressing inked marks onto sheets, many at once",
            Arm => "weapons made for war",
            Armour => "protective coverings for fighters",
            Fortify => "walls and strongholds",
            Engine => "machines that turn the heat of fuel into motion",
            Current => "drawing an unseen force through metal wires",
            Refine => "breaking minerals into purer substances",
            Fly => "machines that fly",
            Clockwork => "springs and toothed wheels that store work and release it steadily",
            Breed => "breeding kept beasts over generations for strength and size",
            Cell => "stacking two metals in brine to draw a steady current",
            Outrigger => "lashed, outrigged canoes for long voyages between islands",
            HideBoat => "hides stretched over light frames into boats",
            Sledge => "runners and skis for hauling over snow and ice",
            Balloon => "great bags of fine cloth that rise on hot air",
            Knot => "knotted cords that keep numbers, accounts and messages",
            Signal => "chains of towers that pass messages by fire, smoke or mirrors",
            Pigeon => "tamed birds that carry messages home",
            Ceramic => "firing fine clays so hot they make hard, keen tools",
            Terrace => "stepped fields cut into hillsides",
            Pond => "raising fish in dug ponds and pens",
            Orchard => "planting and grafting trees for fruit and nuts",
            Mudbrick => "sun-dried bricks and rammed earth",
            Torsion => "war engines driven by twisted cord",
            Incendiary => "burning oils and fiery powders for war",
        }
    }

    /// A noun phrase for an invention's fallback name; `{}` is the main material's name.
    pub fn noun(self) -> &'static str {
        use Technique::*;
        match self {
            Knap => "{} blades",
            Carve => "carved {} tools",
            Kindle => "{} fires",
            Lash => "{}-tipped spears",
            Spring => "{} bows",
            Sew => "{}-hide clothing",
            Weave => "{} weaving",
            Float => "{} rafts",
            Preserve => "{} curing",
            Pottery => "{} pottery",
            Plant => "{} fields",
            Tame => "herds of {}",
            Raise => "{} houses",
            Kiln => "{} kilns",
            Hammer => "beaten {}",
            Smelt => "{} metal",
            Bellows => "{} bellows",
            Char => "{} charcoal",
            Forge => "forged {}",
            Alloy => "{} alloy",
            Cast => "cast {}",
            Irrigate => "{}-lined canals",
            Plough => "{} ploughs",
            Wheel => "{} wheels",
            Ride => "{} riders",
            Sail => "{} sails",
            Hull => "{} ships",
            Mortar => "{} mortar",
            Mark => "{} writing",
            Glass => "{} glass",
            Lens => "{} lenses",
            Remedy => "{} remedies",
            Mill => "{} mills",
            Print => "printing on {}",
            Arm => "{} weapons",
            Armour => "{} armour",
            Fortify => "{} walls",
            Engine => "{} engines",
            Current => "{} wires",
            Refine => "{} refining",
            Fly => "{} flying machines",
            Clockwork => "{} clockwork",
            Breed => "bred {}",
            Cell => "{} cells",
            Outrigger => "{} voyaging canoes",
            HideBoat => "{}-hide boats",
            Sledge => "{} sledges",
            Balloon => "{} balloons",
            Knot => "{} knot-records",
            Signal => "{} signal towers",
            Pigeon => "{} messengers",
            Ceramic => "{} ceramics",
            Terrace => "{} terraces",
            Pond => "{} fish-ponds",
            Orchard => "{} orchards",
            Mudbrick => "{} bricks",
            Torsion => "{} catapults",
            Incendiary => "{} fire",
        }
    }

    /// Techniques whose first invention anywhere is a turning point of history
    /// (the game can pause on them).
    pub fn major(self) -> bool {
        use Technique::*;
        matches!(self, Float | Pottery | Plant | Tame | Smelt | Wheel | Ride | Sail | Hull | Mark | Engine | Current | Fly | Clockwork | Outrigger | Balloon | Ceramic)
    }

    /// Techniques that answer the same need another way. A culture invested in
    /// one of these is slower to take up this one (see `Civ::lock_in`): tools of
    /// metal or of hard ceramic, framed ships or outrigger canoes, writing or
    /// knotted cords, mills, clockwork or bred beasts…
    pub fn rivals(self) -> &'static [Technique] {
        use Technique::*;
        match self {
            Smelt | Forge | Alloy | Cast => &[Ceramic],
            Ceramic => &[Smelt, Forge, Alloy, Cast],
            Hull => &[Outrigger],
            Outrigger => &[Hull],
            Float => &[HideBoat],
            HideBoat => &[Float],
            Mark => &[Knot],
            Knot => &[Mark],
            Signal => &[Pigeon],
            Pigeon => &[Signal],
            Mill => &[Clockwork, Breed],
            Clockwork => &[Mill, Breed],
            Breed => &[Mill, Clockwork],
            Wheel => &[Sledge],
            Sledge => &[Wheel],
            Plough => &[Terrace],
            Terrace => &[Plough],
            Raise | Mortar => &[Mudbrick],
            Mudbrick => &[Raise, Mortar],
            Torsion => &[Incendiary],
            Incendiary => &[Torsion],
            _ => &[],
        }
    }

    /// Rival techniques that fill the same place in a people's life share a
    /// group: within one, only the best answer counts toward capabilities
    /// that otherwise add up (writing *and* knotted cords don't make twice the
    /// records). So a second route is only worth taking up if it's better.
    pub fn group(self) -> Option<usize> {
        use Technique::*;
        match self {
            Float | HideBoat => Some(0),
            Hull | Outrigger => Some(1),
            Mark | Knot => Some(2),
            Signal | Pigeon => Some(3),
            Mill | Clockwork | Breed => Some(4),
            Wheel | Sledge => Some(5),
            Plough | Terrace => Some(6),
            Raise | Mudbrick => Some(7),
            Torsion | Incendiary => Some(8),
            Smelt | Ceramic => Some(9),
            _ => None,
        }
    }

    /// Whether this is a craft of war (it spreads between enemies when other ideas don't).
    pub fn martial(self) -> bool {
        use Technique::*;
        matches!(self, Spring | Ride | Arm | Armour | Fortify | Torsion | Incendiary)
    }

    /// How hard the technique is to hit upon, 0 (anyone tinkering finds it)
    /// to 6 (it takes many tries by many minds). An attempt at a technique of
    /// tier `t` succeeds with chance 0.42^t.
    pub fn tier(self) -> u8 {
        use Technique::*;
        match self {
            Knap | Carve | Kindle | Lash | Weave | Sew | Preserve | Float | Spring => 0,
            Pottery | Plant | Tame | Raise | Hammer | Remedy | Arm => 1,
            Kiln | Irrigate | Mortar | Wheel | Ride | Armour | Fortify | Sail | Plough => 2,
            Smelt | Bellows | Char | Mark | Glass | Cast | Alloy | Forge => 3,
            Hull | Mill | Lens | Print => 4,
            Engine | Refine => 5,
            Current | Fly => 6,
            HideBoat | Sledge | Mudbrick => 1,
            Knot | Pigeon | Pond | Orchard | Terrace => 2,
            Breed | Outrigger | Signal | Ceramic | Torsion => 3,
            Clockwork | Cell | Balloon | Incendiary => 4,
        }
    }

    /// Number of material slots (1 or 2).
    pub fn slots(self) -> usize {
        use Technique::*;
        match self {
            Lash | Spring | Kiln | Alloy | Print | Arm | Engine | Fly | Cell | Outrigger | Balloon | Torsion => 2,
            _ => 1,
        }
    }

    /// Which slot names the invention (its "main" material).
    pub fn main_slot(self) -> usize {
        use Technique::*;
        match self {
            Lash | Arm => 1,
            _ => 0,
        }
    }

    /// Whether a culture with this knowledge can attempt the technique at all.
    pub fn unlocked(self, k: &Ctx) -> bool {
        use Technique::*;
        let c = k.caps;
        let has = |t: Technique| k.techs & t.bit() != 0;
        match self {
            Knap | Carve | Kindle => true,
            Lash => c.get(Cap::Edge) >= 0.15,
            Spring => has(Lash),
            Sew => c.get(Cap::Edge) >= 0.25,
            Weave => has(Lash) || has(Sew),
            Float => has(Lash) || has(Carve),
            Preserve => has(Kindle),
            Pottery => c.get(Cap::Heat) >= 500.0 && (k.settled || c.get(Cap::Store) >= 0.2),
            Plant => (c.get(Cap::Store) >= 0.3 && k.settled) || c.get(Cap::Gather) >= 0.75,
            Tame => has(Lash) || has(Weave),
            Raise => k.settled || c.get(Cap::Store) >= 0.35 || c.get(Cap::Crop) > 0.0,
            Kiln => has(Pottery),
            Hammer => c.get(Cap::Edge) >= 0.15,
            Smelt => c.get(Cap::Heat) >= 750.0,
            Bellows => has(Kiln),
            Char => has(Kiln),
            Forge => has(Smelt) && has(Bellows),
            Alloy => has(Smelt),
            Cast => has(Smelt) && has(Pottery),
            Irrigate => has(Plant) && k.rivers,
            Plough => has(Plant) && k.beast >= 0.3,
            Wheel => has(Carve) && c.get(Cap::Edge) >= 0.35 && k.settled,
            Ride => has(Tame) && k.beast >= 0.3,
            Sail => has(Float) && has(Weave),
            Hull => has(Sail) && c.get(Cap::Edge) >= 0.5,
            Mortar => has(Kiln),
            Mark => k.polity && c.get(Cap::Shelter) >= 0.2,
            Glass => has(Kiln),
            Lens => c.get(Cap::Records) >= 0.4 && (has(Glass) || c.get(Cap::Edge) >= 0.6),
            Remedy => has(Pottery) || has(Preserve),
            Mill => has(Wheel) && (has(Raise) || has(Mudbrick)),
            Print => has(Mark) && (has(Carve) || has(Cast)) && c.get(Cap::Records) >= 0.35,
            Arm => k.war && c.get(Cap::Edge) >= 0.2,
            Armour => k.war && (has(Sew) || has(Smelt)),
            Fortify => k.war && has(Raise),
            Engine => (has(Mill) || has(Clockwork)) && (has(Cast) || has(Forge) || has(Ceramic)) && c.get(Cap::Heat) >= 1200.0 && c.get(Cap::Records) >= 1.0 && c.get(Cap::Power) >= 0.5,
            Current => c.get(Cap::Records) >= 1.3 && (has(Engine) || has(Cell) || c.get(Cap::Power) >= 1.2),
            Refine => has(Glass) && c.get(Cap::Records) >= 1.0,
            Fly => has(Engine) && has(Current) && c.get(Cap::Records) >= 1.7,
            Clockwork => has(Wheel) && (has(Forge) || has(Cast) || has(Spring)) && c.get(Cap::Edge) >= 0.5 && c.get(Cap::Records) >= 0.4,
            Breed => has(Tame) && k.beast >= 0.2 && k.settled,
            Cell => k.metals.len() >= 2 && c.get(Cap::Records) >= 0.8 && (has(Preserve) || has(Refine)),
            Outrigger => has(Float) && has(Lash) && has(Weave) && k.coast >= 0.2,
            HideBoat => has(Sew),
            Sledge => has(Carve) && k.cold >= 0.15,
            Balloon => has(Weave) && has(Sew) && c.get(Cap::Heat) >= 700.0 && c.get(Cap::Records) >= 0.5 && c.get(Cap::Craft) >= 0.3,
            Knot => has(Weave) && (k.settled || k.polity),
            Signal => k.polity && (has(Raise) || has(Mudbrick)) && c.get(Cap::Records) >= 0.2,
            Pigeon => has(Tame) && k.settled,
            Ceramic => has(Kiln) && c.get(Cap::Heat) >= 1150.0,
            Terrace => has(Plant) && k.rugged >= 0.15,
            Pond => k.settled && (k.rivers || k.coast >= 0.15) && (has(Weave) || has(Pottery)),
            Orchard => has(Plant) || (c.get(Cap::Gather) >= 0.6 && k.settled),
            Mudbrick => k.settled || c.get(Cap::Store) >= 0.3,
            Torsion => k.war && has(Spring) && (has(Weave) || has(Sew)) && c.get(Cap::Edge) >= 0.35,
            Incendiary => k.war && ((has(Pottery) && c.get(Cap::Heat) >= 800.0) || has(Refine)),
        }
    }

    /// How good material `m` is in slot `slot` of this technique (0 = unusable).
    pub fn score(self, slot: usize, m: &Material, k: &Ctx) -> f32 {
        use Technique::*;
        let p = &m.props;
        let mineral = matches!(m.source, Source::Mineral(_));
        let kind = match m.source {
            Source::Plant { kind, .. } => Some(kind),
            _ => None,
        };
        let animal = matches!(m.source, Source::Animal(_));
        let wood = kind == Some(PlantKind::Wood);
        // Plain stone: a mineral that isn't an ore, clay, fuel or salt.
        let stone = mineral && p.reducible == 0.0 && p.plasticity < 0.5 && p.fuel < 0.5 && p.preservative < 0.5;
        let metal_known = k.metals.contains(&m.id);
        let edge_of = |p: &worldgen::geology::Props| 0.7 * p.sharpness + 0.3 * p.hardness;
        // Rust: `if cond { value } else { 0.0 }` everywhere below; `.max(0.0)` keeps scores non-negative.
        let v = match (self, slot) {
            (Knap, _) => {
                if stone && p.hardness >= 0.4 { edge_of(p) - 0.1 * p.toughness } else { 0.0 }
            }
            (Carve, _) => {
                if wood || animal || (stone && p.workability >= 0.45) {
                    (0.5 * p.toughness + 0.3 * p.workability + 0.2 * p.hardness) * (k.caps.get(Cap::Edge) / 0.3).min(1.0)
                } else {
                    0.0
                }
            }
            (Kindle, _) => if p.fuel >= 0.3 { p.fuel } else { 0.0 },
            (Lash, 0) | (Spring, 1) => if !mineral && p.fibre >= 0.3 { p.fibre } else { 0.0 },
            (Lash, _) | (Arm, 1) => {
                if (stone && p.sharpness >= 0.3) || metal_known { edge_of(p).max(if metal_known { 0.4 + 0.5 * p.hardness } else { 0.0 }) } else { 0.0 }
            }
            (Spring, _) => if (wood || animal) && p.flexibility >= 0.45 { p.flexibility } else { 0.0 },
            (Sew, _) => if animal { 0.6 * p.insulation + 0.4 * p.toughness } else { 0.0 },
            (Weave, _) => if p.fibre >= 0.35 { p.fibre } else { 0.0 },
            (Float, _) => {
                if p.density > 0.0 && p.density < 1.0 && !animal {
                    0.5 * (1.0 - p.density) + 0.3 * p.toughness + 0.2 * p.workability
                } else {
                    0.0
                }
            }
            (Preserve, _) => p.preservative.max(0.5 * p.fuel) * if p.preservative >= 0.4 || p.fuel >= 0.4 { 1.0 } else { 0.0 },
            (Pottery, _) => {
                if p.plasticity >= 0.45 { p.plasticity * (0.6 + 0.4 * (k.caps.get(Cap::Heat) / 900.0).min(1.0)) } else { 0.0 }
            }
            (Plant, _) => if kind == Some(PlantKind::Staple) && p.tame >= 0.25 { 0.6 * p.nutrition + 0.4 * p.tame } else { 0.0 },
            (Tame, _) => if animal && p.tame >= 0.3 { p.tame * (0.5 + 0.5 * p.nutrition.max(p.strength)) } else { 0.0 },
            (Raise, _) => {
                if stone {
                    // Hard stone is only good if their tools can cut it.
                    let cuttable = (k.caps.get(Cap::Edge) / p.hardness.max(0.1)).min(1.0).max(p.workability);
                    (0.4 * p.hardness + 0.3 * p.toughness + 0.3 * p.workability) * cuttable
                } else if wood {
                    0.5 * p.toughness + 0.3 * p.workability + 0.2 * p.hardness
                } else if p.plasticity >= 0.5 {
                    0.7 * p.plasticity
                } else {
                    0.0
                }
            }
            (Kiln, 0) => {
                if mineral && (p.plasticity >= 0.45 || stone) && p.melting >= 1100.0 { ((p.melting - 1000.0) / 400.0).clamp(0.0, 1.0) } else { 0.0 }
            }
            (Kiln, _) | (Char, _) => if p.fuel >= 0.4 { p.fuel } else { 0.0 },
            (Hammer, _) => if mineral && p.reducible >= 0.95 && p.malleability >= 0.6 { 0.5 + 0.5 * p.lustre } else { 0.0 },
            (Smelt, _) => {
                let heat = k.caps.get(Cap::Heat);
                // Liquid metal needs its melting point; a hot enough fire can also reduce a spongy bloom below it.
                let reachable = p.melting <= heat + 100.0 || (heat >= 1100.0 && p.melting <= heat + 500.0);
                if mineral && p.reducible > 0.0 && reachable { 0.3 * p.reducible + 0.4 * p.hardness + 0.3 * p.toughness } else { 0.0 }
            }
            (Bellows, _) => {
                if animal { p.toughness } else if p.fibre >= 0.5 && p.flexibility >= 0.4 { 0.7 * p.fibre } else { 0.0 }
            }
            (Forge, _) => if metal_known && p.malleability >= 0.4 { 0.5 * p.hardness + 0.3 * p.toughness + 0.2 * p.malleability } else { 0.0 },
            (Alloy, _) => if metal_known { p.hardness } else { 0.0 },
            (Cast, _) => if metal_known && p.melting <= k.caps.get(Cap::Heat) { 0.5 + 0.5 * p.lustre } else { 0.0 },
            (Irrigate, _) | (Plough, _) => {
                if wood || stone || metal_known { 0.5 * p.toughness + 0.5 * p.hardness } else { 0.0 }
            }
            (Wheel, _) => if wood && p.toughness >= 0.5 { 0.6 * p.toughness + 0.2 * p.workability + 0.2 * p.hardness } else { 0.0 },
            (Ride, _) => if animal && p.tame >= 0.35 && p.strength >= 0.35 { 0.6 * p.strength + 0.4 * p.tame } else { 0.0 },
            (Sail, _) => if p.fibre >= 0.45 { 0.7 * p.fibre + 0.3 * p.toughness } else { 0.0 },
            (Hull, _) => if wood { 0.5 * p.toughness + 0.3 * p.workability + 0.2 * p.flexibility } else { 0.0 },
            (Mortar, _) => if mineral && p.binder >= 0.35 { p.binder } else { 0.0 },
            (Mark, _) => {
                (0.7 * p.plasticity).max(if p.fibre >= 0.5 { 0.9 * p.fibre } else { 0.0 }).max(0.8 * p.pigment).max(if stone { 0.6 * p.workability } else { 0.0 })
            }
            (Glass, _) => if mineral && p.transparency >= 0.3 && p.melting <= k.caps.get(Cap::Heat) + 50.0 { p.transparency } else { 0.0 },
            (Lens, _) => {
                let glass = k.techs & Glass.bit() != 0;
                if p.transparency >= 0.6 && (p.hardness >= 0.5 || glass) { p.transparency } else { 0.0 }
            }
            (Remedy, _) => if p.potency >= 0.35 { p.potency } else { 0.0 },
            (Mill, _) => if wood || stone { 0.6 * p.toughness + 0.4 * p.hardness } else { 0.0 },
            (Print, 0) => if p.fibre >= 0.45 && !animal { p.fibre } else { 0.0 },
            (Print, _) => if p.pigment >= 0.4 || p.fuel >= 0.5 { p.pigment.max(0.7 * p.fuel) } else { 0.0 },
            (Arm, _) => if wood { 0.6 * p.toughness + 0.4 * p.flexibility } else { 0.0 },
            (Armour, _) => {
                if animal { 0.7 * p.toughness } else if metal_known { 0.5 * p.toughness + 0.3 * p.malleability + 0.2 * p.hardness } else if wood { 0.4 * p.toughness } else { 0.0 }
            }
            (Fortify, _) => {
                if stone { 0.5 * p.hardness + 0.5 * p.toughness } else if p.plasticity >= 0.5 || p.binder >= 0.4 { 0.6 * p.plasticity.max(p.binder) } else { 0.0 }
            }
            (Engine, 0) => {
                if metal_known {
                    0.5 * p.toughness + 0.3 * p.malleability + 0.2 * (p.melting / 1800.0).min(1.0)
                } else if k.techs & Ceramic.bit() != 0 && mineral && p.plasticity >= 0.45 && p.melting >= 1300.0 {
                    // Fired-ceramic cylinders: workable, if more brittle than metal.
                    0.35 + 0.3 * ((p.melting - 1300.0) / 500.0).clamp(0.0, 1.0)
                } else {
                    0.0
                }
            }
            (Engine, _) => if p.fuel >= 0.55 { p.fuel } else { 0.0 },
            (Current, _) => if metal_known && p.conductivity >= 0.5 { 0.6 * p.conductivity + 0.4 * p.malleability } else { 0.0 },
            (Refine, _) => {
                if mineral { p.preservative.max(p.binder).max(p.pigment).max(p.potency).max(p.fuel) * 0.9 } else { 0.0 }
            }
            (Fly, 0) => {
                if (wood || metal_known) && p.density < 3.0 && p.toughness >= 0.5 { 0.5 * p.toughness + 0.5 * (1.0 - p.density / 3.0) } else { 0.0 }
            }
            (Fly, _) => if p.fibre >= 0.5 { p.fibre } else { 0.0 },
            (Clockwork, _) => {
                if metal_known {
                    0.5 * p.malleability + 0.3 * p.toughness + 0.2 * p.hardness
                } else if wood && p.flexibility >= 0.55 {
                    0.6 * p.flexibility + 0.2 * p.toughness
                } else {
                    0.0
                }
            }
            (Breed, _) => if animal && p.tame >= 0.35 && p.strength >= 0.2 { 0.6 * p.strength + 0.4 * p.tame } else { 0.0 },
            (Cell, 0) => if metal_known && p.conductivity >= 0.3 { 0.7 * p.conductivity + 0.3 * p.malleability } else { 0.0 },
            (Cell, _) => if mineral && p.preservative >= 0.4 { p.preservative } else { 0.0 },
            (Outrigger, 0) => if wood && p.density < 1.0 { 0.4 * (1.0 - p.density) + 0.3 * p.workability + 0.3 * p.toughness } else { 0.0 },
            (Outrigger, _) => if !mineral && p.fibre >= 0.4 { p.fibre } else { 0.0 },
            (HideBoat, _) => if animal && p.toughness >= 0.3 { 0.6 * p.toughness + 0.4 * p.flexibility } else { 0.0 },
            (Sledge, _) => if (wood || animal) && p.toughness >= 0.3 { 0.5 * p.toughness + 0.3 * p.flexibility + 0.2 * p.workability } else { 0.0 },
            (Balloon, 0) => if !mineral && p.fibre >= 0.55 { 0.7 * p.fibre + 0.3 * p.toughness } else { 0.0 },
            (Balloon, _) => if p.fuel >= 0.4 { p.fuel } else { 0.0 },
            (Knot, _) => if !mineral && p.fibre >= 0.4 { 0.6 * p.fibre + 0.4 * p.toughness } else { 0.0 },
            (Signal, _) => {
                if mineral && (p.lustre >= 0.5 || p.transparency >= 0.5) {
                    0.8 * p.lustre.max(p.transparency)
                } else if p.fuel >= 0.5 {
                    0.6 * p.fuel
                } else {
                    0.0
                }
            }
            // Fliers are light for their size (see materials::animal_props).
            (Pigeon, _) => if animal && p.density < 0.9 && p.tame >= 0.25 { 0.5 + 0.5 * p.tame } else { 0.0 },
            (Ceramic, _) => {
                if mineral && p.plasticity >= 0.45 && p.melting >= 1250.0 {
                    let heat = ((k.caps.get(Cap::Heat) - 1100.0) / 300.0).clamp(0.3, 1.0);
                    (0.5 * p.plasticity + 0.5 * ((p.melting - 1200.0) / 500.0).clamp(0.0, 1.0)) * heat
                } else {
                    0.0
                }
            }
            (Terrace, _) => if stone { 0.6 * p.toughness + 0.4 * p.workability } else if wood { 0.3 * p.toughness } else { 0.0 },
            (Pond, _) => if p.plasticity >= 0.4 { 0.6 * p.plasticity } else if !mineral && p.fibre >= 0.35 { 0.8 * p.fibre } else { 0.0 },
            (Orchard, _) => if wood { 0.4 * p.workability + 0.3 * p.toughness + 0.3 * p.flexibility } else { 0.0 },
            (Mudbrick, _) => if mineral && p.plasticity >= 0.35 { 0.6 * p.plasticity + 0.4 * p.binder.max(0.3) } else { 0.0 },
            (Torsion, 0) => if !mineral && p.fibre >= 0.45 { 0.6 * p.fibre + 0.4 * p.toughness } else { 0.0 },
            (Torsion, _) => if wood && p.toughness >= 0.4 { 0.6 * p.toughness + 0.4 * p.hardness } else { 0.0 },
            (Incendiary, _) => {
                let refine = k.techs & Refine.bit() != 0;
                if p.fuel >= 0.55 { p.fuel * if refine { 1.0 } else { 0.7 } } else { 0.0 }
            }
        };
        v.max(0.0)
    }

    /// The capabilities an invention of this technique gives, with quality
    /// `q` (the materials' average score) and the materials' properties.
    /// Values are absolute for "max" capabilities and contributions for the rest.
    pub fn effects(self, q: f32, mats: &[&Material], k: &Ctx) -> Vec<(Cap, f32)> {
        use Cap::*;
        use Technique::*;
        let p = &mats[0].props;
        let c = k.caps;
        // Rust: `vec![...]` builds the list of (capability, value) pairs directly.
        match self {
            Knap => vec![(Edge, 0.15 + 0.5 * q), (Hunt, 0.25 * q), (Gather, 0.05)],
            Carve => vec![(Gather, 0.2 * q), (Hunt, 0.1 * q), (Shelter, 0.1 * q), (Edge, 0.1 + 0.2 * q)],
            Kindle => vec![(Heat, 550.0 + 300.0 * q), (Warmth, 4.0 + 3.0 * q), (Gather, 0.15)],
            Lash => vec![(Hunt, 0.35 * q), (Arms, 0.3 * q)],
            Spring => vec![(Hunt, 0.5 * q), (Arms, 0.4 * q)],
            Sew => vec![(Warmth, 6.0 + 12.0 * q)],
            Weave => vec![(Fish, 0.3 * q), (Store, 0.2 * q), (Warmth, 3.0 + 4.0 * q * p.insulation.max(0.3)), (Prestige, 0.05)],
            Float => vec![(Boat, 1.0 + 1.5 * q), (Fish, 0.3 * q), (Haul, 0.05)],
            Preserve => vec![(Store, 0.2 + 0.4 * q)],
            Pottery => vec![(Store, 0.45 * q), (Gather, 0.2 * q), (Shelter, 0.1 * q), (Prestige, 0.05)],
            Plant => vec![(Crop, q), (Farm, 0.1)],
            Tame => {
                let mut v = vec![(Beast, q), (Herd, 0.2 * q)];
                if p.strength >= 0.35 {
                    v.push((Haul, 0.3 * p.strength));
                    v.push((Farm, 0.15 * p.strength));
                }
                if p.insulation >= 0.4 && p.fibre >= 0.4 {
                    v.push((Warmth, 4.0 * p.fibre));
                }
                v
            }
            Raise => vec![(Shelter, 0.2 + 0.6 * q), (Warmth, 2.0 + 3.0 * q), (Guard, 0.15 * q)],
            Kiln => vec![(Heat, 850.0 + 350.0 * q), (Store, 0.1), (Craft, 0.1)],
            Hammer => vec![(Prestige, 0.3 * p.lustre), (Edge, 0.15 + 0.25 * p.hardness), (Craft, 0.05)],
            Smelt => vec![
                (Edge, 0.35 + 0.6 * (0.6 * p.hardness + 0.4 * p.toughness)),
                (Arms, 0.3 * q),
                (Craft, 0.2 * q),
                (Prestige, 0.15 * p.lustre),
                (Farm, 0.1 * p.hardness),
            ],
            Bellows => vec![(Heat, (c.get(Heat) + 200.0 + 100.0 * q).min(1650.0))],
            Char => vec![(Heat, (c.get(Heat) + 100.0 + 200.0 * q).min(1100.0 + 550.0 * q))],
            Forge => vec![(Edge, 0.45 + 0.7 * q), (Arms, 0.4 * q), (Farm, 0.15 * q), (Shelter, 0.1 * q), (Craft, 0.15 * q)],
            Alloy => vec![(Edge, 0.5 + 0.7 * q), (Arms, 0.35 * q), (Prestige, 0.1)],
            Cast => vec![(Craft, 0.3), (Prestige, 0.2 * p.lustre), (Arms, 0.1)],
            Irrigate => vec![(Water, 0.4 + 0.4 * q), (Farm, 0.15)],
            Plough => vec![(Farm, (0.3 + 0.4 * q) * k.beast.max(0.3))],
            Wheel => vec![(Haul, (0.3 + 0.3 * q) * (0.5 + k.beast)), (Craft, 0.15)],
            Ride => vec![(Haul, 0.5 * q), (Arms, 0.5 * q)],
            Sail => vec![(Boat, 3.0 + 3.0 * q), (Haul, 0.2 * q), (Fish, 0.1)],
            Hull => vec![(Boat, 6.0 + 6.0 * q), (Haul, 0.3 * q)],
            Mortar => vec![(Shelter, 0.1 + 0.4 * q), (Guard, 0.3 * q)],
            Mark => vec![(Records, 0.2 + 0.3 * q)],
            Glass => vec![(Prestige, 0.3 * q), (Store, 0.05), (Craft, 0.1)],
            Lens => vec![(Records, 0.2), (Heal, 0.2), (Craft, 0.1)],
            Remedy => vec![(Heal, 0.2 + 0.5 * q)],
            Mill => vec![(Power, 0.4 + 0.3 * q), (Farm, 0.1), (Craft, 0.2)],
            Print => vec![(Records, 0.35 + 0.25 * q)],
            Arm => vec![(Arms, 0.3 + 0.6 * q)],
            Armour => vec![(Guard, 0.2 + 0.4 * q), (Arms, 0.15 * q)],
            Fortify => vec![(Guard, 0.3 + 0.5 * q)],
            Engine => vec![(Power, 1.0 + 1.0 * q), (Haul, 0.6 * q), (Boat, c.get(Boat).max(8.0 + 4.0 * q)), (Craft, 0.5 * q), (Records, 0.2)],
            Current => vec![(Power, 0.8 + 0.6 * q), (Records, 0.5), (Craft, 0.3), (Heal, 0.1)],
            Refine => vec![(Farm, 0.4), (Heal, 0.3 * q), (Arms, 0.2), (Craft, 0.2), (Records, 0.2)],
            Fly => vec![(Haul, 0.8 * q), (Boat, 20.0), (Arms, 0.4 * q)],
            Clockwork => vec![(Power, 0.3 + 0.3 * q), (Craft, 0.1 + 0.3 * q), (Records, 0.15), (Haul, 0.1)],
            Breed => vec![(Power, 0.25 + 0.4 * q), (Haul, 0.3 * q), (Farm, 0.15 * q), (Herd, 0.3), (Arms, 0.15 * q)],
            Cell => vec![(Power, 0.3 + 0.2 * q), (Records, 0.2), (Craft, 0.2), (Heal, 0.05)],
            Outrigger => vec![(Boat, 4.0 + 5.0 * q), (Fish, 0.25 * q), (Haul, 0.1)],
            HideBoat => vec![(Boat, 1.0 + 2.0 * q), (Fish, 0.25 * q)],
            Sledge => vec![(Haul, 0.25 + 0.35 * q), (Hunt, 0.1 * q), (Warmth, 1.0)],
            Balloon => vec![(Boat, c.get(Boat).max(5.0 + 5.0 * q)), (Haul, 0.1), (Records, 0.15), (Arms, 0.1)],
            Knot => vec![(Records, 0.15 + 0.25 * q)],
            Signal => vec![(Records, 0.2 + 0.2 * q), (Guard, 0.2), (Haul, 0.05)],
            Pigeon => vec![(Records, 0.2 + 0.2 * q), (Guard, 0.05)],
            Ceramic => vec![(Edge, 0.35 + 0.55 * q), (Craft, 0.2 + 0.2 * q), (Store, 0.1), (Prestige, 0.15 * q), (Farm, 0.05)],
            Terrace => vec![(Farm, 0.2 + 0.3 * q), (Water, 0.2)],
            Pond => vec![(Fish, 0.4 + 0.4 * q), (Store, 0.1), (Farm, 0.05)],
            Orchard => vec![(Gather, 0.25 + 0.35 * q), (Store, 0.1), (Prestige, 0.05)],
            Mudbrick => vec![(Shelter, 0.2 + 0.5 * q), (Warmth, 2.0 + 2.0 * q), (Guard, 0.15 * q)],
            Torsion => vec![(Arms, 0.35 + 0.45 * q), (Guard, 0.15)],
            Incendiary => vec![(Arms, 0.4 + 0.5 * q), (Guard, 0.1)],
        }
    }
}

/// What a culture knows, and the circumstances that open techniques up.
pub struct Ctx<'a> {
    pub caps: &'a Caps,
    /// Known techniques (bits from [`Technique::bit`]).
    pub techs: u64,
    /// Metals they have freed or worked (material ids).
    pub metals: &'a [u32],
    pub settled: bool,
    pub polity: bool,
    pub war: bool,
    pub rivers: bool,
    /// Strength of the strongest beast they keep (0 if none).
    pub beast: f32,
    /// Shares of their people living in cold country, in rugged hills, and on coasts (0–1).
    pub cold: f32,
    pub rugged: f32,
    pub coast: f32,
}

/// One invention: a technique applied to particular materials.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Invention {
    pub id: u32,
    pub technique: Technique,
    pub materials: Vec<u32>,
    pub need: Need,
    pub quality: f32,
    pub effects: Vec<(Cap, f32)>,
    /// The culture that came up with it, and when.
    pub culture: u32,
    pub year: u64,
    pub name: String,
    pub description: String,
    /// Renamed by the player (the language model leaves it alone then).
    pub custom_name: bool,
    /// Named and described by the language model.
    pub llm: bool,
}

/// Everything a culture knows: its inventions, and what follows from them.
/// Only `inventions` is saved; the rest is recomputed.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Know {
    pub inventions: Vec<u32>,
    #[serde(skip)]
    pub techs: u64,
    #[serde(skip)]
    pub caps: Caps,
    /// Best value per technique per capability (sum-type capabilities add these up).
    // Rust: a Vec of fixed-size arrays: one [f32; CAPS] row per technique.
    #[serde(skip)]
    pub best: Vec<[f32; CAPS]>,
    #[serde(skip)]
    pub crops: Vec<u32>,
    #[serde(skip)]
    pub beasts: Vec<u32>,
    #[serde(skip)]
    pub metals: Vec<u32>,
}

/// What every culture can do before any invention.
pub fn base_caps(winged: bool) -> Caps {
    let mut c = Caps::default();
    c.0[Cap::Edge as usize] = 0.1;
    c.0[Cap::Hunt as usize] = 0.1;
    c.0[Cap::Gather as usize] = 0.15;
    c.0[Cap::Shelter as usize] = 0.05;
    // A winged people can fly across narrow straits.
    c.0[Cap::Boat as usize] = if winged { 2.0 } else { 0.0 };
    c
}

impl Know {
    /// Recomputes techniques, capabilities, crops, beasts and metals from the inventions.
    pub fn recompute(&mut self, inventions: &[Invention], mats: &Materials, winged: bool) {
        self.techs = 0;
        self.best = vec![[0.0; CAPS]; TECHS];
        self.crops.clear();
        self.beasts.clear();
        self.metals.clear();
        for &id in &self.inventions {
            let inv = &inventions[id as usize];
            self.techs |= inv.technique.bit();
            let row = &mut self.best[inv.technique as usize];
            for &(c, v) in &inv.effects {
                row[c as usize] = row[c as usize].max(v);
            }
            // Rust: `let main = ...; if !vec.contains(&main) { vec.push(main) }` keeps each id once.
            let main = inv.materials[0];
            match inv.technique {
                Technique::Plant if !self.crops.contains(&main) => self.crops.push(main),
                Technique::Tame if !self.beasts.contains(&main) => self.beasts.push(main),
                Technique::Smelt | Technique::Hammer if !self.metals.contains(&main) => self.metals.push(main),
                _ => {}
            }
        }
        let mut caps = base_caps(winged);
        // Rival groups count once each, by their best member (see `Technique::group`).
        let mut group_best = [[0.0f32; CAPS]; GROUPS];
        for t in Technique::ALL {
            let row = &self.best[t as usize];
            for c in Cap::ALL {
                let i = c as usize;
                if c.is_max() {
                    caps.0[i] = caps.0[i].max(row[i]);
                } else if let Some(g) = t.group() {
                    group_best[g][i] = group_best[g][i].max(row[i]);
                } else {
                    caps.0[i] += row[i];
                }
            }
        }
        for g in &group_best {
            for c in Cap::ALL.iter().filter(|c| !c.is_max()) {
                caps.0[*c as usize] += g[*c as usize];
            }
        }
        // The strongest beast pulls ploughs and carts.
        let _ = mats;
        self.caps = caps;
    }

    /// The strength of the strongest kept beast.
    pub fn beast_strength(&self, mats: &Materials) -> f32 {
        self.beasts.iter().map(|&b| mats.get(b).props.strength).fold(0.0, f32::max)
    }

    pub fn knows(&self, t: Technique) -> bool {
        self.techs & t.bit() != 0
    }

    /// How much an invention with these effects would add to what's known,
    /// weighted by how well it answers `need`.
    pub fn gain(&self, t: Technique, effects: &[(Cap, f32)], need: Need) -> f32 {
        let mut g = 0.0;
        for &(c, v) in effects {
            let cur = if c.is_max() {
                self.caps.get(c)
            } else {
                // The best so far from this technique, or from any rival in its group.
                let of = |u: Technique| self.best.get(u as usize).map_or(0.0, |row| row[c as usize]);
                match t.group() {
                    Some(g) => Technique::ALL.iter().filter(|u| u.group() == Some(g)).map(|&u| of(u)).fold(0.0, f32::max),
                    None => of(t),
                }
            };
            g += need.weight(c) * (v - cur).max(0.0) / c.scale();
        }
        g
    }
}
