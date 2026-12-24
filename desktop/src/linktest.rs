//! State of the link test: which radio is followed, and what was counted.
//! It goes on behind other applications, so the way can be watched in GPS.
use crate::gps::Gps;
use crate::live::Live;
use mv_deck::linktest::LinkTest;
use mv_deck::protocol::radio::Radio;

#[derive(Default)]
pub struct LinkState {
    pub radio: Option<Radio>,
    pub test: Option<LinkTest>,
    pub running: bool,
    /// The counted packets came over the air, not from the simulator.
    pub hardware: bool,
    pub message: Option<String>,
    /// Number of the next packet in the radio's list.
    next: u64,
    /// The simulator's sender is on its way.
    walking: bool,
}

impl LinkState {
    pub fn radio(&self) -> Radio {
        self.radio.unwrap_or(Radio::Lora)
    }

    pub fn start(&mut self, link: &Live) {
        let log = &link.devices.radios[self.radio() as usize];
        self.next = log.dropped + log.packets.len() as u64;
        self.test = Some(LinkTest::default());
        self.hardware = link.source.is_hardware();
        (self.running, self.message) = (true, None);
    }

    pub fn stop(&mut self) {
        self.running = false;
    }

    /// Call every frame: count what arrived since the last one.
    pub fn poll(&mut self, link: &Live, gps: &Gps) {
        if self.running && (!link.running() || link.source.is_hardware() != self.hardware) {
            self.stop();
        }
        if self.walking != self.running && link.running() {
            self.walking = self.running;
            link.simulate_walk(self.walking);
        }
        let (true, Some(test)) = (self.running, &mut self.test) else {
            return;
        };
        // A made-up place says nothing about a real signal, nor the other way.
        let place = gps
            .fix()
            .filter(|f| f.valid && gps.line.is_hardware() == self.hardware)
            .and_then(|f| f.latitude.zip(f.longitude));
        let log = &link.devices.radios[self.radio.unwrap_or(Radio::Lora) as usize];
        let end = log.dropped + log.packets.len() as u64;
        // The list was cleared.
        if self.next > end {
            self.next = 0;
        }
        let from = self.next.saturating_sub(log.dropped) as usize;
        for h in log.packets.iter().skip(from) {
            test.take(h, place);
        }
        self.next = end;
    }
}
