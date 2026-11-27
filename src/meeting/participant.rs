//! Who is in the call.

use gpui_kit::SharedString;

pub type ParticipantId = u64;

/// The local participant's ID; simulated participants count up from 1.
pub const LOCAL_ID: ParticipantId = 0;

#[derive(Clone, Debug)]
pub struct Participant {
    pub id: ParticipantId,
    pub name: SharedString,
    pub muted: bool,
    /// Whether the participant sends video. Simulated participants show a stand-in picture.
    pub camera: bool,
    pub speaking: bool,
}

/// Names for simulated participants, used in order.
const NAMES: [&str; 7] = [
    "Maya Chen",
    "Jonas Weber",
    "Priya Raman",
    "Leo Martins",
    "Sofia Rossi",
    "Omar Haddad",
    "Elena Petrova",
];

pub const MAX_SIMULATED: usize = NAMES.len();

/// The `ix`-th simulated participant (0-based). Every third one has the camera off, so both tile states show.
pub fn simulated(ix: usize) -> Participant {
    Participant {
        id: ix as ParticipantId + 1,
        name: NAMES[ix % NAMES.len()].into(),
        muted: ix % 4 == 3,
        camera: ix % 3 != 1,
        speaking: false,
    }
}
