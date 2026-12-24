//! Wi-Fi networks nearby: reading what `nmcli` lists, and how crowded the
//! channels are.

/// The fields asked for, in this order.
pub const FIELDS: &str = "IN-USE,BSSID,SSID,FREQ,CHAN,SIGNAL,SECURITY,DEVICE";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Band {
    #[default]
    Low,
    /// 5 GHz.
    Middle,
    /// 6 GHz.
    High,
}

impl Band {
    pub fn of(mhz: u32) -> Option<Self> {
        match mhz {
            2_400..=2_500 => Some(Self::Low),
            // 5.9 GHz channels up to 177 still belong to it.
            5_150..=5_895 => Some(Self::Middle),
            5_925..=7_125 => Some(Self::High),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "2.4 GHz",
            Self::Middle => "5 GHz",
            Self::High => "6 GHz",
        }
    }

    /// First and last frequency on the chart, MHz.
    pub fn range(self) -> (u32, u32) {
        match self {
            Self::Low => (2_400, 2_484),
            Self::Middle => (5_150, 5_895),
            Self::High => (5_925, 7_125),
        }
    }

    /// Channels to mark on the chart, with their frequencies.
    pub fn marks(self) -> Vec<(u32, u32)> {
        match self {
            Self::Low => (1..=13).map(|c| (c, 2_407 + 5 * c)).collect(),
            Self::Middle => [36, 52, 100, 116, 132, 149, 165]
                .map(|c| (c, 5_000 + 5 * c))
                .to_vec(),
            Self::High => [1, 33, 65, 97, 129, 161, 193, 225]
                .map(|c| (c, 5_950 + 5 * c))
                .to_vec(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Safety {
    /// Anyone can join, and nearby devices can read what is not encrypted
    /// by itself.
    Open,
    /// WEP or the first WPA alone: broken long ago.
    Weak,
    Protected,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Network {
    /// This computer is connected through it.
    pub used: bool,
    /// The transmitter's address. One network may have several.
    pub address: String,
    /// Empty when the network hides its name.
    pub name: String,
    pub mhz: u32,
    pub channel: u32,
    /// Quality from 0 to 100, as NetworkManager works it out.
    pub signal: u8,
    /// As listed, such as `WPA2` or `WPA1 WPA2`; empty when open.
    pub security: String,
    /// The computer's interface that heard it.
    pub device: String,
}

impl Network {
    pub fn band(&self) -> Option<Band> {
        Band::of(self.mhz)
    }

    pub fn safety(&self) -> Safety {
        let mut kinds = self.security.split_whitespace().peekable();
        if kinds.peek().is_none() {
            return Safety::Open;
        }
        let good = |k: &str| k.starts_with("WPA2") || k.starts_with("WPA3") || k == "802.1X";
        if kinds.any(good) {
            Safety::Protected
        } else if self.security.starts_with("OWE") {
            // Encrypted, but without a password.
            Safety::Protected
        } else {
            Safety::Weak
        }
    }
}

/// Split a line of nmcli's terse output. A colon or backslash inside a field
/// comes with a backslash before it.
fn fields(line: &str) -> Vec<String> {
    let mut all = vec![String::new()];
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        let last = all.last_mut().expect("never empty");
        match c {
            ':' => all.push(String::new()),
            '\\' => last.extend(chars.next()),
            c => last.push(c),
        }
    }
    all
}

/// Read the list. Lines that do not fit are left out, and counted.
pub fn parse(text: &str) -> (Vec<Network>, usize) {
    let mut bad = 0;
    let mut all: Vec<Network> = Vec::new();
    for line in text.lines().filter(|l| !l.trim().is_empty()) {
        let f = fields(line);
        let read = || {
            let [used, address, name, mhz, channel, signal, security, device] = &f[..] else {
                return None;
            };
            Some(Network {
                used: used == "*",
                address: address.clone(),
                // A name that is all control characters is a hidden one.
                name: name.chars().filter(|c| !c.is_control()).collect(),
                mhz: mhz.split(' ').next()?.parse().ok()?,
                channel: channel.parse().ok()?,
                signal: signal.parse().ok().filter(|s| *s <= 100)?,
                security: security.clone(),
                device: device.clone(),
            })
        };
        match read() {
            Some(n) => all.push(n),
            None => bad += 1,
        }
    }
    all.sort_by(|a, b| {
        let key = |n: &Network| (!n.used, 100 - n.signal);
        key(a).cmp(&key(b)).then_with(|| a.address.cmp(&b.address))
    });
    (all, bad)
}

/// The three channels of the 2.4 GHz band that do not disturb one another.
pub const APART: [u32; 3] = [1, 6, 11];

/// How much is going on around a 2.4 GHz channel: every network counts with
/// its signal, less the farther away it is. A network fills about 20 MHz,
/// four channels to each side. How busy the networks are is not known.
pub fn crowd(networks: &[Network], channel: u32) -> f64 {
    networks
        .iter()
        .filter(|n| n.band() == Some(Band::Low))
        .map(|n| {
            let apart = f64::from(n.channel.abs_diff(channel).min(5));
            f64::from(n.signal) * (5.0 - apart) / 5.0
        })
        .sum()
}

/// The least crowded of [`APART`], when there is something to choose from.
pub fn quietest(networks: &[Network]) -> Option<u32> {
    let any = networks.iter().any(|n| n.band() == Some(Band::Low));
    let by = |a: &u32, b: &u32| crowd(networks, *a).total_cmp(&crowd(networks, *b));
    any.then(|| APART.into_iter().min_by(by)).flatten()
}

/// Made-up networks for trying the screen without Wi-Fi. `t_s` lets the
/// signals move a little.
pub fn example(t_s: f64) -> Vec<Network> {
    let list = [
        ("Example home", 2_437, 6, 82, "WPA2", true),
        ("Example home", 5_180, 36, 64, "WPA2 WPA3", false),
        ("Example neighbour", 2_412, 1, 55, "WPA1 WPA2", false),
        ("Example cafe", 2_422, 3, 41, "", false),
        ("Example printer", 2_437, 6, 33, "WPA2", false),
        ("Example old router", 2_462, 11, 28, "WEP", false),
        ("", 5_500, 100, 37, "WPA2", false),
        ("Example upstairs", 5_745, 149, 22, "WPA2", false),
    ];
    let mut all: Vec<Network> = Vec::new();
    for (k, (name, mhz, channel, signal, security, used)) in list.into_iter().enumerate() {
        let wave = ((t_s / (7.0 + k as f64)) + k as f64).sin() * 5.0;
        all.push(Network {
            used,
            address: format!("02:00:00:00:00:{:02X}", k + 1),
            name: name.into(),
            mhz,
            channel,
            signal: (f64::from(signal) + wave) as u8,
            security: security.into(),
            device: "example".into(),
        });
    }
    all.sort_by_key(|n| (!n.used, 100 - n.signal));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The output of nmcli 1.46.0 for a stand-in NetworkManager with
    /// invented networks; only the star and the last two lines are added.
    const LIST: &str = r" :02\:00\:00\:00\:00\:01:Test home:2412 MHz:1:78:WPA1 WPA2:wlan0
 :02\:00\:00\:00\:00\:04::5180 MHz:36:64:WPA1 WPA2:wlan0
*:02\:00\:00\:00\:00\:02:Casa\: etaj\\1:2437 MHz:6:55:WPA1 WPA2:wlan0
 :02\:00\:00\:00\:00\:05:Cafea ☕:5500 MHz:100:40:WPA1 WPA2:wlan0
 :02\:00\:00\:00\:00\:03:Test open:2462 MHz:11:31::wlan0
 :02\:00\:00\:00\:00\:06:Old:2462 MHz:11:30:WEP:wlan0
not a network
";

    #[test]
    fn reads_what_nmcli_prints() {
        let (all, bad) = parse(LIST);
        assert_eq!((all.len(), bad), (6, 1));
        assert!(all[0].used);
        assert_eq!(all[0].name, r"Casa: etaj\1");
        assert_eq!(all[0].address, "02:00:00:00:00:02");
        assert_eq!((all[1].mhz, all[1].channel, all[1].signal), (2_412, 1, 78));
        assert_eq!(
            (all[2].name.as_str(), all[2].band()),
            ("", Some(Band::Middle))
        );
        assert_eq!(all[3].name, "Cafea ☕");
        assert_eq!(all[4].safety(), Safety::Open);
        assert_eq!(all[5].safety(), Safety::Weak);
        assert_eq!(all[0].safety(), Safety::Protected);
        assert_eq!(parse(""), (Vec::new(), 0));
    }

    #[test]
    fn protection_is_told_from_its_name() {
        let mut n = example(0.0).remove(0);
        for (text, want) in [
            ("WPA2", Safety::Protected),
            ("WPA2 WPA3", Safety::Protected),
            ("WPA2 802.1X", Safety::Protected),
            ("OWE", Safety::Protected),
            ("WPA1", Safety::Weak),
            ("WEP", Safety::Weak),
            ("", Safety::Open),
        ] {
            n.security = text.into();
            assert_eq!(n.safety(), want, "{text}");
        }
    }

    #[test]
    fn the_quietest_channel_has_the_least_around_it() {
        let (all, _) = parse(LIST);
        // 78 on 1, 55 on 6 and 61 on 11, none of them in reach of another.
        assert_eq!(crowd(&all, 1), 78.0);
        assert_eq!(quietest(&all), Some(6));
        // A strong network on 4 disturbs both 1 and 6.
        let mut n = all[1].clone();
        (n.channel, n.mhz, n.signal) = (4, 2_427, 100);
        assert_eq!(crowd(&[n.clone()], 1), 40.0);
        assert_eq!(crowd(&[n.clone()], 6), 60.0);
        assert_eq!(quietest(&[n]), Some(11));
        assert_eq!(quietest(&[]), None);
        // Networks at 5 GHz do not count.
        assert_eq!(crowd(&all[2..3], 36), 0.0);
    }

    #[test]
    fn channels_lie_on_the_charts() {
        for b in [Band::Low, Band::Middle, Band::High] {
            let (lo, hi) = b.range();
            for (c, mhz) in b.marks() {
                assert!((lo..=hi).contains(&mhz) && Band::of(mhz) == Some(b), "{c}");
            }
        }
        for n in example(3.0) {
            assert!(n.band().is_some() && n.address.starts_with("02:"));
        }
    }
}
