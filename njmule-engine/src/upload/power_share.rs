// SPDX-FileCopyrightText: 2026 Salvatore Coppola and the njMule contributors
// SPDX-License-Identifier: GPL-3.0-or-later

//! Manual and automatic PowerShare policy for shared files.
//!
//! PowerShare prioritizes rare files in the upload queue (`FriendSlot -> PowerShare -> Normal`)
//! while capping the share of upload slots it may occupy so at least one normal-queue slot always
//! remains available when non-PowerShare peers are waiting.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::io;
use std::path::Path;
use std::str::FromStr;
use std::time::{Duration, Instant};

use crate::persist::{atomic_files, property_lines};

/// Sidecar file keeping per-file PowerShare overrides so `known.met` stays eMule-compatible.
pub const FILE_NAME: &str = "powershare.properties";
/// Default percentage of upload slots PowerShare may occupy (while leaving at least 1 normal slot).
pub const DEFAULT_SLOT_PERCENT: u32 = 75;
pub const MIN_SLOT_PERCENT: u32 = 10;
pub const MAX_SLOT_PERCENT: u32 = 95;
/// Default number of complete copies uploaded before automatic PowerShare stops (`0` = unlimited).
pub const DEFAULT_STOP_COPIES: u32 = 3;
pub const MAX_STOP_COPIES: u32 = 100;
/// Maximum length of the keyword filter text.
pub const MAX_KEYWORDS_LEN: usize = 4_096;
/// Automatic PowerShare turns on when estimated complete sources are at most this many.
pub const AUTO_ON_MAX_COMPLETE: u32 = 2;
/// Automatic PowerShare turns off when estimated complete sources reach at least this many.
pub const AUTO_OFF_MIN_COMPLETE: u32 = 5;
/// Minimum time between automatic PowerShare state flips for one file (hysteresis).
pub const AUTO_HYSTERESIS: Duration = Duration::from_secs(30 * 60);

/// Global PowerShare mode stored in preferences (`upload.powerShare`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PowerShareGlobal {
    #[default]
    Off,
    Auto,
    On,
}

impl PowerShareGlobal {
    pub fn name(self) -> &'static str {
        match self {
            Self::Off => "OFF",
            Self::Auto => "AUTO",
            Self::On => "ON",
        }
    }
}

impl fmt::Display for PowerShareGlobal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

impl FromStr for PowerShareGlobal {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        match s.trim().to_ascii_uppercase().as_str() {
            "OFF" => Ok(Self::Off),
            "AUTO" => Ok(Self::Auto),
            "ON" => Ok(Self::On),
            _ => Err(format!("not a PowerShare mode (OFF, AUTO or ON): {s}")),
        }
    }
}

/// Per-file PowerShare override (`Default` follows the global preference).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum PowerShareFileMode {
    #[default]
    Default,
    Off,
    Auto,
    On,
}

impl PowerShareFileMode {
    pub const ALL: [Self; 4] = [Self::Default, Self::Off, Self::Auto, Self::On];

    pub fn name(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Off => "off",
            Self::Auto => "auto",
            Self::On => "on",
        }
    }

    pub fn of_name(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|mode| mode.name().eq_ignore_ascii_case(text.trim()))
    }
}

impl FromStr for PowerShareFileMode {
    type Err = String;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        Self::of_name(s).ok_or_else(|| format!("not a file PowerShare mode: {s}"))
    }
}

/// Evaluated global PowerShare policy derived from preferences.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PowerSharePolicy {
    pub global: PowerShareGlobal,
    pub slot_percent: u32,
    pub stop_copies: u32,
    pub keywords: Vec<String>,
}

impl Default for PowerSharePolicy {
    fn default() -> Self {
        Self {
            global: PowerShareGlobal::Off,
            slot_percent: DEFAULT_SLOT_PERCENT,
            stop_copies: DEFAULT_STOP_COPIES,
            keywords: Vec::new(),
        }
    }
}

impl PowerSharePolicy {
    /// Builds a policy from preference fields, splitting `keywords_raw` on commas, pipes,
    /// semicolons or newlines.
    pub fn from_raw(global: PowerShareGlobal, slot_percent: u32, stop_copies: u32, keywords_raw: &str) -> Self {
        let keywords = keywords_raw
            .split([',', '|', ';', '\n', '\r'])
            .map(|part| part.trim().to_ascii_lowercase())
            .filter(|part| !part.is_empty())
            .collect();
        Self {
            global,
            slot_percent: slot_percent.clamp(MIN_SLOT_PERCENT, MAX_SLOT_PERCENT),
            stop_copies: stop_copies.min(MAX_STOP_COPIES),
            keywords,
        }
    }

    /// Whether `file_name` matches the optional keyword filter (empty filter matches everything).
    pub fn matches_keywords(&self, file_name: &str) -> bool {
        if self.keywords.is_empty() {
            return true;
        }
        let lower = file_name.to_ascii_lowercase();
        self.keywords.iter().any(|kw| lower.contains(kw))
    }
}

/// Whether `total_transferred` has reached `stop_copies` full copies of a file of `file_size` bytes.
pub fn stop_copies_reached(file_size: u64, total_transferred: u64, stop_copies: u32) -> bool {
    if stop_copies == 0 || file_size == 0 {
        return false;
    }
    let threshold = u128::from(file_size).saturating_mul(u128::from(stop_copies));
    u128::from(total_transferred) >= threshold
}

/// Maximum simultaneous slots that may be assigned to PowerShare peers.
///
/// When `normal_waiting` is true and `target_slots >= 2`, at least one slot is always reserved for
/// the normal queue so normal peers can never starve. When `target_slots <= 1` and a normal peer
/// waits, returns `0` if normal peers should keep the single slot, or `1` if no normal peer waits.
pub fn max_power_share_slots(target_slots: usize, slot_percent: u32, normal_waiting: bool) -> usize {
    if target_slots == 0 {
        return 0;
    }
    if !normal_waiting {
        return target_slots;
    }
    if target_slots == 1 {
        return 0;
    }
    let percent = usize::try_from(slot_percent.clamp(MIN_SLOT_PERCENT, MAX_SLOT_PERCENT)).unwrap_or(75);
    let raw = target_slots.saturating_mul(percent).checked_div(100).unwrap_or(0).max(1);
    raw.min(target_slots.saturating_sub(1))
}

#[derive(Debug, Clone, Copy)]
struct AutoDecision {
    active: bool,
    changed_at: Instant,
    // Made before anyone told how many clients have the file: the first count decides anew.
    guessed: bool,
}

/// Tracks per-file overrides and automatic hysteresis transitions.
#[derive(Debug, Default)]
pub struct PowerShareState {
    overrides: HashMap<[u8; 16], PowerShareFileMode>,
    auto: HashMap<[u8; 16], AutoDecision>,
}

impl PowerShareState {
    /// Loads per-file PowerShare overrides from `file`, ignoring missing or malformed entries.
    pub fn load(file: &Path) -> Self {
        let mut state = Self::default();
        let Ok(text) = atomic_files::read(file, |bytes| {
            String::from_utf8(bytes.to_vec()).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        }) else {
            return state;
        };
        for (key, value) in property_lines::parse(&text) {
            let Some(hash) = decode_hash(&key) else {
                continue;
            };
            if let Some(mode) = PowerShareFileMode::of_name(&value)
                && mode != PowerShareFileMode::Default
            {
                state.overrides.insert(hash, mode);
            }
        }
        state
    }

    /// Saves per-file overrides atomically to `file`.
    pub fn save(&self, file: &Path) -> io::Result<()> {
        let mut sorted: BTreeMap<String, &str> = BTreeMap::new();
        for (hash, mode) in &self.overrides {
            if *mode != PowerShareFileMode::Default {
                sorted.insert(data_encoding::HEXUPPER.encode(hash), mode.name());
            }
        }
        let mut text = "# njMule per-file PowerShare settings.\n".to_owned();
        for (key, val) in sorted {
            property_lines::append(&mut text, &key, val);
        }
        atomic_files::write(file, text.as_bytes())
    }

    /// Returns the configured per-file mode (`Default` when none is set).
    pub fn mode(&self, hash: &[u8; 16]) -> PowerShareFileMode {
        self.overrides.get(hash).copied().unwrap_or(PowerShareFileMode::Default)
    }

    /// Updates the per-file mode and resets its automatic hysteresis timer.
    pub fn set_mode(&mut self, hash: [u8; 16], mode: PowerShareFileMode) {
        if mode == PowerShareFileMode::Default {
            self.overrides.remove(&hash);
        } else {
            self.overrides.insert(hash, mode);
        }
        self.auto.remove(&hash);
    }

    /// Drops cached automatic hysteresis entries for unshared files (keeping manual overrides).
    pub fn retain_auto_for(&mut self, shared: &HashSet<[u8; 16]>) {
        self.auto.retain(|hash, _| shared.contains(hash));
    }

    fn effective_mode(&self, hash: &[u8; 16], policy: &PowerSharePolicy) -> PowerShareFileMode {
        match self.mode(hash) {
            PowerShareFileMode::Default => match policy.global {
                PowerShareGlobal::Off => PowerShareFileMode::Off,
                PowerShareGlobal::Auto => PowerShareFileMode::Auto,
                PowerShareGlobal::On => PowerShareFileMode::On,
            },
            explicit => explicit,
        }
    }

    /// Whether any file may be PowerShared.
    pub fn is_in_use(&self, policy: &PowerSharePolicy) -> bool {
        policy.global != PowerShareGlobal::Off || !self.overrides.is_empty()
    }

    /// Whether how many clients have the file decides if it is PowerShared.
    pub fn is_automatic(
        &self,
        hash: &[u8; 16],
        file_name: &str,
        file_size: u64,
        total_transferred: u64,
        policy: &PowerSharePolicy,
    ) -> bool {
        self.effective_mode(hash, policy) == PowerShareFileMode::Auto
            && !stop_copies_reached(file_size, total_transferred, policy.stop_copies)
            && policy.matches_keywords(file_name)
    }

    /// Evaluates whether `hash` is currently actively PowerShared under `policy`.
    #[allow(clippy::too_many_arguments)]
    pub fn evaluate(
        &mut self,
        hash: [u8; 16],
        file_name: &str,
        file_size: u64,
        total_transferred: u64,
        complete_sources: Option<u32>,
        policy: &PowerSharePolicy,
        now: Instant,
    ) -> bool {
        let effective = self.effective_mode(&hash, policy);
        match effective {
            PowerShareFileMode::Off | PowerShareFileMode::Default => {
                self.auto.remove(&hash);
                false
            }
            PowerShareFileMode::On => {
                self.auto.remove(&hash);
                true
            }
            PowerShareFileMode::Auto => {
                if !self.is_automatic(&hash, file_name, file_size, total_transferred, policy) {
                    self.auto.insert(hash, AutoDecision { active: false, changed_at: now, guessed: false });
                    return false;
                }
                let guessed = complete_sources.is_none();
                match self.auto.get(&hash).copied().filter(|prev| !prev.guessed || guessed) {
                    None => {
                        let active = complete_sources.is_some_and(|c| c <= AUTO_ON_MAX_COMPLETE);
                        self.auto.insert(hash, AutoDecision { active, changed_at: now, guessed });
                        active
                    }
                    Some(prev) => {
                        if now.saturating_duration_since(prev.changed_at) < AUTO_HYSTERESIS {
                            return prev.active;
                        }
                        let next = if prev.active {
                            !complete_sources.is_some_and(|c| c >= AUTO_OFF_MIN_COMPLETE)
                        } else {
                            complete_sources.is_some_and(|c| c <= AUTO_ON_MAX_COMPLETE)
                        };
                        if next != prev.active {
                            self.auto.insert(hash, AutoDecision { active: next, changed_at: now, guessed });
                        }
                        next
                    }
                }
            }
        }
    }
}

fn decode_hash(text: &str) -> Option<[u8; 16]> {
    let trimmed = text.trim();
    if trimmed.len() != 32 {
        return None;
    }
    let bytes = data_encoding::HEXLOWER_PERMISSIVE.decode(trimmed.as_bytes()).ok()?;
    <[u8; 16]>::try_from(bytes).ok()
}
