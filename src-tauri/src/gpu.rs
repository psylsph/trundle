//! Linux draws a window on the card the desktop runs on. With the monitor
//! plugged into the motherboard that is the processor's own small graphics,
//! even with a far faster card fitted. Mesa's `DRI_PRIME` picks another card.

use std::path::{Path, PathBuf};

const NVIDIA: &str = "0x10de";

fn read(dir: &Path, file: &str) -> Option<String> {
    let text = std::fs::read_to_string(dir.join(file)).ok()?;
    Some(text.trim().to_owned())
}

/// The cards in `drm`, leaving out their sockets (`card0-DP-1`).
fn cards(drm: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(drm)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|entry| {
            entry
                .file_name()
                .to_str()
                .and_then(|name| name.strip_prefix("card"))
                .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        })
        .map(|entry| entry.path().join("device"))
        .collect()
}

/// Memory of an AMD card in its own slot; `None` for anything else. Memory
/// alone will not do, as built-in graphics can be lent a lot of it, but only
/// a separate card has a power cap to set.
fn dedicated_memory(card: &Path) -> Option<u64> {
    std::fs::read_dir(card.join("hwmon"))
        .ok()?
        .flatten()
        .find(|entry| entry.path().join("power1_cap").exists())?;
    read(card, "mem_info_vram_total")?.parse().ok()
}

/// The `DRI_PRIME` value for the best card, or `None` to leave things alone:
/// one card only, no separate AMD card, or a desktop on NVIDIA, whose own
/// driver does not follow `DRI_PRIME`.
fn best_card(drm: &Path) -> Option<String> {
    let cards = cards(drm);
    let on_nvidia = cards.iter().any(|card| {
        read(card, "boot_vga").as_deref() == Some("1")
            && read(card, "vendor").as_deref() == Some(NVIDIA)
    });
    if cards.len() < 2 || on_nvidia {
        return None;
    }
    let (_, best) = cards
        .iter()
        .filter_map(|card| Some((dedicated_memory(card)?, card)))
        .max()?;
    let uevent = read(best, "uevent")?;
    let slot = uevent
        .lines()
        .find_map(|line| line.strip_prefix("PCI_SLOT_NAME="))?;
    Some(format!("pci-{}", slot.replace([':', '.'], "_")))
}

/// Draw on the best card. A `DRI_PRIME` already set wins (`DRI_PRIME=0` keeps
/// the desktop's card). Must run first thing, before any thread starts.
pub fn use_best_card() {
    if std::env::var_os("DRI_PRIME").is_some() {
        return;
    }
    if let Some(card) = best_card(Path::new("/sys/class/drm")) {
        eprintln!("drawing on graphics card {card}");
        // SAFETY: called at the top of `run`, while this is the only thread.
        unsafe { std::env::set_var("DRI_PRIME", card) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GB: u64 = 1 << 30;

    struct Card {
        slot: &'static str,
        vendor: &'static str,
        boot: bool,
        memory: Option<u64>,
        capped: bool,
    }

    const BUILT_IN: Card = Card {
        slot: "0000:51:00.0",
        vendor: "0x1002",
        boot: true,
        memory: Some(GB / 2),
        capped: false,
    };
    const SEPARATE: Card = Card {
        slot: "0000:03:00.0",
        vendor: "0x1002",
        boot: false,
        memory: Some(12 * GB),
        capped: true,
    };

    fn best(cards: &[Card]) -> Option<String> {
        let drm = tempfile::tempdir().unwrap();
        for (i, card) in cards.iter().enumerate() {
            std::fs::create_dir_all(drm.path().join(format!("card{i}-DP-1"))).unwrap();
            let dir = drm.path().join(format!("card{i}/device"));
            let hwmon = dir.join("hwmon/hwmon3");
            std::fs::create_dir_all(&hwmon).unwrap();
            let write = |file: &str, text: String| std::fs::write(dir.join(file), text).unwrap();
            write("vendor", format!("{}\n", card.vendor));
            write("boot_vga", format!("{}\n", u8::from(card.boot)));
            write("uevent", format!("DRIVER=x\nPCI_SLOT_NAME={}\n", card.slot));
            if let Some(memory) = card.memory {
                write("mem_info_vram_total", format!("{memory}\n"));
            }
            if card.capped {
                std::fs::write(hwmon.join("power1_cap"), "220000000\n").unwrap();
            }
        }
        best_card(drm.path())
    }

    #[test]
    fn the_separate_card_is_picked_over_built_in_graphics() {
        let found = best(&[BUILT_IN, SEPARATE]);
        assert_eq!(found.as_deref(), Some("pci-0000_03_00_0"));
    }

    #[test]
    fn built_in_graphics_lent_more_memory_still_lose() {
        let lent = Card {
            memory: Some(16 * GB),
            ..BUILT_IN
        };
        assert_eq!(best(&[lent, SEPARATE]).as_deref(), Some("pci-0000_03_00_0"));
    }

    #[test]
    fn the_larger_of_two_separate_cards_is_picked() {
        let larger = Card {
            slot: "0000:0a:00.0",
            memory: Some(16 * GB),
            ..SEPARATE
        };
        let found = best(&[BUILT_IN, SEPARATE, larger]);
        assert_eq!(found.as_deref(), Some("pci-0000_0a_00_0"));
    }

    #[test]
    fn nothing_changes_without_a_better_card_to_use() {
        assert_eq!(best(&[]), None);
        assert_eq!(best(&[SEPARATE]), None);
        assert_eq!(best(&[BUILT_IN]), None);
        let intel = Card {
            vendor: "0x8086",
            boot: false,
            memory: None,
            ..BUILT_IN
        };
        assert_eq!(best(&[BUILT_IN, intel]), None);
    }

    #[test]
    fn a_desktop_on_nvidia_is_left_alone() {
        let nvidia = Card {
            vendor: NVIDIA,
            memory: None,
            ..BUILT_IN
        };
        assert_eq!(best(&[nvidia, SEPARATE]), None);
    }
}
