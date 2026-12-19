//! Per-key lighting ids for the Logitech G515 LS TKL (ISO layout).
//!
//! Verified on hardware (`hwd perkey-map`): every key below lights the
//! physical key of the same name. Ids follow Solaar's table
//! (main block: id = HID usage - 3). Ids >= 153 (media/logo) are rejected by
//! this keyboard (HID++ error 0x02) and are deliberately not listed.

/// A physical key: display name, firmware id, and keyboard row (0 = top).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    pub name: &'static str,
    pub id: u8,
    pub row: u8,
}

const fn k(name: &'static str, id: u8, row: u8) -> Key {
    Key { name, id, row }
}

/// All keys, in physical order (row by row, left to right).
pub const G515_TKL_ISO: &[Key] = &[
    // row 0: function row
    k("Esc", 38, 0),
    k("F1", 55, 0),
    k("F2", 56, 0),
    k("F3", 57, 0),
    k("F4", 58, 0),
    k("F5", 59, 0),
    k("F6", 60, 0),
    k("F7", 61, 0),
    k("F8", 62, 0),
    k("F9", 63, 0),
    k("F10", 64, 0),
    k("F11", 65, 0),
    k("F12", 66, 0),
    k("PrtSc", 67, 0),
    k("ScrLk", 68, 0),
    k("Pause", 69, 0),
    // row 1: number row
    k("`", 50, 1),
    k("1", 27, 1),
    k("2", 28, 1),
    k("3", 29, 1),
    k("4", 30, 1),
    k("5", 31, 1),
    k("6", 32, 1),
    k("7", 33, 1),
    k("8", 34, 1),
    k("9", 35, 1),
    k("0", 36, 1),
    k("-", 42, 1),
    k("=", 43, 1),
    k("Backspace", 39, 1),
    k("Insert", 70, 1),
    k("Home", 71, 1),
    k("PgUp", 72, 1),
    // row 2
    k("Tab", 40, 2),
    k("Q", 17, 2),
    k("W", 23, 2),
    k("E", 5, 2),
    k("R", 18, 2),
    k("T", 20, 2),
    k("Y", 25, 2),
    k("U", 21, 2),
    k("I", 9, 2),
    k("O", 15, 2),
    k("P", 16, 2),
    k("[", 44, 2),
    k("]", 45, 2),
    k("Delete", 73, 2),
    k("End", 74, 2),
    k("PgDn", 75, 2),
    // row 3
    k("Caps", 54, 3),
    k("A", 1, 3),
    k("S", 19, 3),
    k("D", 4, 3),
    k("F", 6, 3),
    k("G", 7, 3),
    k("H", 8, 3),
    k("J", 10, 3),
    k("K", 11, 3),
    k("L", 12, 3),
    k(";", 48, 3),
    k("'", 49, 3),
    k("#", 47, 3),
    k("Enter", 37, 3),
    // row 4
    k("LShift", 105, 4),
    k("<>", 97, 4),
    k("Z", 26, 4),
    k("X", 24, 4),
    k("C", 3, 4),
    k("V", 22, 4),
    k("B", 2, 4),
    k("N", 14, 4),
    k("M", 13, 4),
    k(",", 51, 4),
    k(".", 52, 4),
    k("/", 53, 4),
    k("RShift", 109, 4),
    k("Up", 79, 4),
    // row 5: bottom row
    k("LCtrl", 104, 5),
    k("LWin", 107, 5),
    k("LAlt", 106, 5),
    k("Space", 41, 5),
    k("RAlt", 110, 5),
    k("RWin", 111, 5),
    k("Menu", 98, 5),
    k("RCtrl", 108, 5),
    k("Left", 77, 5),
    k("Down", 78, 5),
    k("Right", 76, 5),
];

/// Find a key by display name (case-insensitive).
pub fn by_name(name: &str) -> Option<&'static Key> {
    G515_TKL_ISO
        .iter()
        .find(|k| k.name.eq_ignore_ascii_case(name))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn ids_and_names_are_unique() {
        let ids: HashSet<_> = G515_TKL_ISO.iter().map(|k| k.id).collect();
        let names: HashSet<_> = G515_TKL_ISO
            .iter()
            .map(|k| k.name.to_ascii_lowercase())
            .collect();
        assert_eq!(ids.len(), G515_TKL_ISO.len());
        assert_eq!(names.len(), G515_TKL_ISO.len());
    }

    #[test]
    fn lookup() {
        assert_eq!(by_name("esc").unwrap().id, 38);
        assert_eq!(by_name("A").unwrap().id, 1);
        assert_eq!(by_name("Space").unwrap().id, 41);
        assert!(by_name("nope").is_none());
    }

    #[test]
    fn hardware_verified_key_count() {
        assert_eq!(G515_TKL_ISO.len(), 88);
    }
}
