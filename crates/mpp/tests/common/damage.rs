//! Damages a file at random, and counts the memory that is used. Shared by the tests of the reader and of the program.

use std::alloc::{GlobalAlloc, Layout, System};
use std::io::{Cursor, Read, Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

/// Counts the memory in use, and refuses to go over a gigabyte.
struct Counted;
static USED: AtomicUsize = AtomicUsize::new(0);
pub static PEAK: AtomicUsize = AtomicUsize::new(0);

unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let now = USED.fetch_add(l.size(), Relaxed) + l.size();
        if now > 1 << 30 {
            USED.fetch_sub(l.size(), Relaxed);
            return std::ptr::null_mut();
        }
        PEAK.fetch_max(now, Relaxed);
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        USED.fetch_sub(l.size(), Relaxed);
        unsafe { System.dealloc(p, l) }
    }
}

#[global_allocator]
static MEMORY: Counted = Counted;

/// The same number damages a file the same way every time.
pub struct Dice(pub u64);
impl Dice {
    pub fn next(&mut self, below: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((z ^ (z >> 31)) % below.max(1) as u64) as usize
    }
}

/// Changes bytes here and there, some to the large numbers that make a count or a place absurd.
pub fn change(b: &mut [u8], d: &mut Dice) {
    for _ in 0..1 + d.next(30) {
        let at = d.next(b.len());
        if d.next(2) == 0 {
            b[at] = d.next(256) as u8;
        } else if let Some(four) = b.get_mut(at & !3..(at & !3) + 4) {
            four.copy_from_slice(&[0xff, 0xff, 0xff, [0x7f, 0xff, 0x00][d.next(3)]]);
        }
    }
}

pub fn damaged(good: &[u8], number: u64) -> Vec<u8> {
    let (mut b, mut d) = (good.to_vec(), Dice(number));
    match number % 8 {
        0..=2 => change(&mut b, &mut d),
        3 => b.truncate(d.next(good.len())),
        _ => {
            let mut file = cfb::CompoundFile::open(Cursor::new(b)).unwrap();
            let tables: Vec<_> = file.walk().filter(|e| e.is_stream() && !e.is_empty()).map(|e| e.path().to_path_buf()).collect();
            let tables: Vec<_> = tables
                .into_iter()
                .filter(|p| {
                    let p = p.to_string_lossy();
                    p.contains("   114") && (p.contains("TBknd") || p.ends_with("Props"))
                })
                .collect();
            for _ in 0..1 + d.next(4) {
                let mut s = file.open_stream(&tables[d.next(tables.len())]).unwrap();
                let mut data = vec![];
                s.read_to_end(&mut data).unwrap();
                change(&mut data, &mut d);
                s.seek(SeekFrom::Start(0)).unwrap();
                s.write_all(&data).unwrap();
                s.flush().unwrap();
            }
            b = file.into_inner().into_inner();
        }
    }
    b
}
