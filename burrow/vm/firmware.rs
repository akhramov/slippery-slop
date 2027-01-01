//! Lets the screen have any size.

use crate::Result;

/// QEMU's own firmware for the display, which has a list of sizes.
pub const QEMU: &str = "/usr/share/qemu/vgabios-stdvga.bin";

fn entry(width: u16, height: u16) -> [u8; 5] {
    let ([a, b], [c, d]) = (width.to_le_bytes(), height.to_le_bytes());
    [a, b, c, d, 32]
}

/// Replaces one of the sizes by this, unless it is there.
pub fn with_size(mut rom: Vec<u8>, width: u16, height: u16) -> Result<Vec<u8>> {
    let (old, new) = (entry(3840, 2160), entry(width, height));
    if rom.windows(5).any(|bytes| bytes == new) {
        return Ok(rom);
    }
    let places: Vec<_> = (0..rom.len()).filter(|&i| rom[i..].starts_with(&old)).collect();
    let size = rom.get(2).map_or(0, |blocks| usize::from(*blocks) * 512);
    let (&[at], 1..) = (&places[..], rom.len().min(size)) else {
        return Err("QEMU's display firmware is not as expected, so --size has to be one that it knows".into());
    };
    rom[at..at + 5].copy_from_slice(&new);
    // All of its bytes add up to 0.
    let sum = rom[..size].iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte));
    rom[size - 1] = rom[size - 1].wrapping_sub(sum);
    Ok(rom)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rom(sizes: &[(u16, u16)]) -> Vec<u8> {
        let mut rom = vec![0x55, 0xAA, 1];
        rom.extend(sizes.iter().flat_map(|&(width, height)| entry(width, height)));
        rom.resize(600, 7);
        rom
    }

    #[test]
    fn replaces_a_size() {
        let new = with_size(rom(&[(800, 600), (3840, 2160)]), 1234, 777).unwrap();
        assert_eq!(new[8..13], entry(1234, 777));
        assert_eq!(new[..512].iter().fold(0u8, |sum, byte| sum.wrapping_add(*byte)), 0);
        assert_eq!(new[512..], [7; 88]);
    }

    #[test]
    fn keeps_what_it_knows() {
        let old = rom(&[(800, 600)]);
        assert_eq!(with_size(old.clone(), 800, 600).unwrap(), old);
    }

    #[test]
    fn refuses_others() {
        assert!(with_size(rom(&[(800, 600)]), 1234, 777).is_err());
        assert!(with_size(rom(&[(3840, 2160), (3840, 2160)]), 1234, 777).is_err());
        assert!(with_size(Vec::new(), 1234, 777).is_err());
    }
}
