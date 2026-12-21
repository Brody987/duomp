use anyhow::{Result, ensure};

use crate::saves::{self, Known};

pub const PIECE: usize = 16 << 10;
pub type Hash = [u8; 32];

pub fn hash(packed: &[u8]) -> Hash {
    *blake3::hash(packed).as_bytes()
}

fn pieces(size: usize) -> usize {
    size.div_ceil(PIECE)
}

#[derive(Debug)]
pub struct Assembly {
    pub hash: Hash,
    data: Vec<u8>,
    have: Vec<bool>,
}

impl Assembly {
    pub fn new(hash: Hash, size: usize) -> Result<Assembly> {
        ensure!((64..=saves::MOST).contains(&size), "the save has a strange size");
        Ok(Assembly { hash, data: vec![0; size], have: vec![false; pieces(size)] })
    }

    pub fn size(&self) -> usize {
        self.data.len()
    }

    pub fn len_of(&self, n: usize) -> Option<usize> {
        (n < self.have.len()).then(|| PIECE.min(self.data.len() - n * PIECE))
    }

    pub fn put(&mut self, n: usize, piece: &[u8]) -> Result<()> {
        let len = self.len_of(n);
        ensure!(len == Some(piece.len()), "a piece of the save doesn't fit");
        if !self.have[n] {
            self.data[n * PIECE..][..piece.len()].copy_from_slice(piece);
            self.have[n] = true;
        }
        Ok(())
    }

    pub fn got(&self) -> usize {
        self.have.iter().enumerate().filter(|h| *h.1).filter_map(|(n, _)| self.len_of(n)).sum()
    }

    pub fn done(&self) -> bool {
        self.have.iter().all(|h| *h)
    }

    pub fn bits(&self) -> Vec<u8> {
        let mut out = vec![0; self.have.len().div_ceil(8)];
        for (n, _) in self.have.iter().enumerate().filter(|h| *h.1) {
            out[n / 8] |= 1 << (n % 8);
        }
        out
    }

    pub fn finish(self) -> Result<Vec<u8>> {
        ensure!(self.done(), "the save isn't complete");
        ensure!(hash(&self.data) == self.hash, "the save arrived damaged");
        Ok(self.data)
    }
}

pub fn wanted(size: usize, bits: &[u8]) -> Result<Vec<usize>> {
    let count = pieces(size);
    ensure!(bits.len() == count.div_ceil(8), "a strange answer about the save");
    Ok((0..count).filter(|n| bits[n / 8] & (1 << (n % 8)) == 0).collect())
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Choice {
    Off,
    Have,
    Waiting,
    Get,
}

pub fn choose(on: bool, known: &Known, offered: &Hash) -> Choice {
    if !on {
        Choice::Off
    } else if known.installed.as_ref() == Some(offered) {
        Choice::Have
    } else if known.planned.as_ref() == Some(offered) {
        Choice::Waiting
    } else {
        Choice::Get
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Loading {
    pub host: String,
    pub got: usize,
    pub size: usize,
    pub step: Step,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Step {
    Getting,
    Checking,
    Ready,
    Failed(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packed(size: usize) -> Vec<u8> {
        (0..size).map(|i| (i * 7 + i / 251) as u8).collect()
    }

    #[test]
    fn pieces_come_in_any_order_some_twice_some_lost_and_the_save_is_whole() {
        let data = packed(5 * PIECE + 123);
        let mut a = Assembly::new(hash(&data), data.len()).unwrap();
        let piece = |n: usize| &data[n * PIECE..data.len().min((n + 1) * PIECE)];
        assert_eq!((a.len_of(5), a.len_of(6)), (Some(123), None));
        for n in [5, 4, 4, 3, 1, 0] {
            a.put(n, piece(n)).unwrap();
        }
        assert!(!a.done() && a.got() == data.len() - PIECE);
        assert_eq!(wanted(data.len(), &a.bits()).unwrap(), [2]);
        a.put(4, &vec![0; PIECE]).unwrap();
        a.put(2, piece(2)).unwrap();
        assert!(a.done() && wanted(data.len(), &a.bits()).unwrap().is_empty());
        assert_eq!(a.finish().unwrap(), data);
    }

    #[test]
    fn pieces_that_dont_fit_and_strange_sizes_are_refused() {
        let data = packed(2 * PIECE + 10);
        let mut a = Assembly::new(hash(&data), data.len()).unwrap();
        assert!(a.put(3, &data[..10]).is_err());
        assert!(a.put(2, &data[..11]).is_err());
        assert!(a.put(0, &data[..PIECE - 1]).is_err());
        assert_eq!(a.got(), 0);
        for size in [0, 63, saves::MOST + 1, usize::MAX] {
            assert!(Assembly::new([0; 32], size).is_err(), "{size}");
        }
        assert!(Assembly::new([0; 32], saves::MOST).is_ok());
        assert!(wanted(data.len(), &[0, 0]).is_err());
        assert!(wanted(data.len(), &[]).is_err());
    }

    #[test]
    fn a_save_that_isnt_the_one_announced_is_refused() {
        let data = packed(PIECE + 500);
        let mut a = Assembly::new(hash(b"something else"), data.len()).unwrap();
        a.put(0, &data[..PIECE]).unwrap();
        assert!(Assembly::new(hash(&data), data.len()).unwrap().finish().unwrap_err().to_string().contains("isn't complete"));
        a.put(1, &data[PIECE..]).unwrap();
        assert!(a.finish().unwrap_err().to_string().contains("damaged"));
        let mut a = Assembly::new(hash(&data), data.len()).unwrap();
        let mut bad = data[PIECE..].to_vec();
        bad[3] ^= 1;
        a.put(0, &data[..PIECE]).unwrap();
        a.put(1, &bad).unwrap();
        assert!(a.finish().is_err());
    }

    #[test]
    fn the_same_save_isnt_fetched_again() {
        let (h, other) = (hash(b"host's"), hash(b"older"));
        let none = Known::default();
        assert_eq!(choose(true, &none, &h), Choice::Get);
        assert_eq!(choose(false, &none, &h), Choice::Off);
        assert_eq!(choose(true, &Known { installed: Some(h), planned: None }, &h), Choice::Have);
        assert_eq!(choose(true, &Known { installed: Some(other), planned: Some(h) }, &h), Choice::Waiting);
        assert_eq!(choose(true, &Known { installed: Some(other), planned: Some(other) }, &h), Choice::Get);
    }
}
