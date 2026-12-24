//! The two places for the program in the ESP32's flash, and which one runs.
//!
//! The maker's ready-made bootloader does not go back to the previous
//! program by itself, so this program does: when it starts for the second
//! time without having been confirmed, it hands over to the other place. A
//! program that crashes before this point can only be replaced over J120.
use esp_bootloader_esp_idf::ota::OtaImageState as State;
use esp_bootloader_esp_idf::ota_updater::OtaUpdater;
use esp_bootloader_esp_idf::partitions::{
    read_partition_table, AppPartitionSubType as Place, AutoFlashRegion, Error, FlashStorage,
    PartitionEntry, PartitionType, PARTITION_TABLE_MAX_LEN,
};
use mv_deck_drivers::update::{Store, SECTOR};

const PLACES: [Place; 2] = [Place::Ota0, Place::Ota1];

pub struct Slots {
    flash: Option<FlashStorage<'static>>,
    table: [u8; PARTITION_TABLE_MAX_LEN],
    /// The place that does not run, for the new program. Kept, because
    /// reading the table again for every part takes longer than writing it.
    other: Option<PartitionEntry>,
}

/// What the start of this program means.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Start {
    Normal,
    /// First start of a new program.
    Trial,
    /// Second start without a confirmation: the other program has to run.
    Failed,
}

impl Slots {
    pub fn new(flash: Option<FlashStorage<'static>>) -> Self {
        Self {
            flash,
            table: [0; PARTITION_TABLE_MAX_LEN],
            other: None,
        }
    }

    fn with<R>(
        &mut self,
        run: impl FnOnce(&mut OtaUpdater<'_, 'static>) -> Result<R, Error>,
    ) -> Option<R> {
        let mut updater = OtaUpdater::new(self.flash.as_mut()?, &mut self.table).ok()?;
        run(&mut updater).ok()
    }

    /// Which place runs now, 0 or 1.
    fn running(&mut self) -> Option<u8> {
        let table = read_partition_table(self.flash.as_mut()?, &mut self.table).ok()?;
        match table.booted_partition().ok()??.partition_type() {
            PartitionType::App(p) => PLACES.iter().position(|q| *q == p).map(|n| n as u8),
            _ => None,
        }
    }

    fn select(&mut self, place: u8, state: State) -> bool {
        self.with(|u| {
            let mut data = u.ota_data()?;
            data.set_current_app_partition(PLACES[usize::from(place)])?;
            data.set_current_ota_state(state)
        })
        .is_some()
    }

    /// Called first of all. Returns the running place and what to do, or
    /// `None` when the flash was not laid out for updates.
    pub fn start(&mut self) -> Option<(u8, Start)> {
        let place = self.running()?;
        let chosen = self.with(|u| u.selected_partition())?;
        let state = self.with(|u| u.current_ota_state());
        let table = read_partition_table(self.flash.as_mut()?, &mut self.table).ok()?;
        let other = PartitionType::App(PLACES[usize::from(1 - place)]);
        self.other = Some(table.find_partition(other).ok()??);
        // Nothing was chosen yet, or the chosen program was damaged and the
        // bootloader took this one instead.
        if chosen != PLACES[usize::from(place)] {
            self.select(place, State::Valid).then_some(())?;
            return Some((place, Start::Normal));
        }
        Some((
            place,
            match state {
                Some(State::New) => {
                    // Without this mark there would be no way back.
                    self.select(place, State::PendingVerify).then_some(())?;
                    Start::Trial
                }
                Some(State::PendingVerify) => Start::Failed,
                _ => Start::Normal,
            },
        ))
    }

    /// Hand over to the other place at the next restart.
    pub fn go_back(&mut self, place: u8) -> bool {
        self.select(1 - place, State::Valid)
    }
}

impl Slots {
    /// The place for the new program. It refuses to touch the running one.
    fn target<R>(
        &mut self,
        run: impl FnOnce(&mut AutoFlashRegion<'_, 'static>) -> Result<R, Error>,
    ) -> bool {
        match (self.flash.as_mut(), &self.other) {
            (Some(flash), Some(other)) => run(&mut other.as_auto_flash_region(flash)).is_ok(),
            _ => false,
        }
    }
}

impl Store for Slots {
    fn space(&mut self) -> u32 {
        self.other.as_ref().map_or(0, |p| p.len())
    }

    fn erase(&mut self, at: u32) -> bool {
        self.target(|p| p.erase(at, at + SECTOR))
    }

    fn write(&mut self, at: u32, data: &[u8]) -> bool {
        self.target(|p| p.write(at, data))
    }

    fn read(&mut self, at: u32, data: &mut [u8]) -> bool {
        self.target(|p| p.read(at, data))
    }

    fn choose(&mut self) -> bool {
        // The next place is the one written above: only two exist.
        self.with(|u| {
            u.activate_next_partition()?;
            u.set_current_ota_state(State::New)
        })
        .is_some()
    }

    fn keep(&mut self) -> bool {
        self.with(|u| u.set_current_ota_state(State::Valid))
            .is_some()
    }
}
