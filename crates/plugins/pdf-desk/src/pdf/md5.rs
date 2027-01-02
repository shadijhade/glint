//! MD5 and RC4, which are too weak for anything new. Most locked PDFs are locked with them.

/// How far each step turns its sum: four numbers for each of the four rounds.
const TURNS: [u32; 16] = [7, 12, 17, 22, 5, 9, 14, 20, 4, 11, 16, 23, 6, 10, 15, 21];

/// What each step adds: the sines of the numbers from 1 on.
fn sine(step: usize) -> u32 {
    let angle = f64::from(u32::try_from(step + 1).unwrap_or(u32::MAX));
    glint_num::saturating_u32((angle.sin().abs() * 4_294_967_296.0).floor())
}

/// The hash of a message.
#[must_use]
pub fn md5(message: &[u8]) -> [u8; 16] {
    static SINES: std::sync::LazyLock<[u32; 64]> = std::sync::LazyLock::new(|| std::array::from_fn(sine));
    // Behind the message come a 1 bit, zeros, and its length in bits, so that whole blocks of 64 bytes are there.
    let mut padded = message.to_vec();
    padded.push(0x80);
    padded.resize((message.len() + 9).next_multiple_of(64) - 8, 0);
    padded.extend((message.len() as u64 * 8).to_le_bytes());
    let mut state: [u32; 4] = [0x6745_2301, 0xefcd_ab89, 0x98ba_dcfe, 0x1032_5476];
    for block in padded.as_chunks::<64>().0 {
        let words = block.as_chunks::<4>().0;
        let [mut a, mut b, mut c, mut d] = state;
        for (step, sine) in SINES.iter().enumerate() {
            let round = step / 16;
            let (mixed, word) = match round {
                0 => ((b & c) | (!b & d), step),
                1 => ((d & b) | (!d & c), (5 * step + 1) % 16),
                2 => (b ^ c ^ d, (3 * step + 5) % 16),
                _ => (c ^ (b | !d), (7 * step) % 16),
            };
            let word = words.get(word).map_or(0, |word| u32::from_le_bytes(*word));
            let sum = a.wrapping_add(mixed).wrapping_add(*sine).wrapping_add(word);
            let turned = b.wrapping_add(sum.rotate_left(TURNS[round * 4 + step % 4]));
            (a, d, c, b) = (d, c, b, turned);
        }
        for (held, more) in state.iter_mut().zip([a, b, c, d]) {
            *held = held.wrapping_add(more);
        }
    }
    let mut hash = [0; 16];
    for (part, word) in hash.as_chunks_mut::<4>().0.iter_mut().zip(state) {
        *part = word.to_le_bytes();
    }
    hash
}

/// Locks or opens bytes: both are the same. The next bytes go on where the last ones ended.
pub struct Rc4 {
    state: [u8; 256],
    at: u8,
    other: u8,
}

impl Rc4 {
    /// With this key, which isn't empty.
    #[must_use]
    pub fn new(key: &[u8]) -> Self {
        let mut state: [u8; 256] = std::array::from_fn(|at| u8::try_from(at).unwrap_or(0));
        let mut other = 0_u8;
        for (at, own) in (0..256).zip(key.iter().cycle()) {
            other = other.wrapping_add(state[at]).wrapping_add(*own);
            state.swap(at, usize::from(other));
        }
        Self { state, at: 0, other: 0 }
    }

    /// The `bytes` locked, or opened.
    #[must_use]
    pub fn goes_over(&mut self, bytes: &[u8]) -> Vec<u8> {
        let one = |byte: &u8| {
            self.at = self.at.wrapping_add(1);
            let at = usize::from(self.at);
            self.other = self.other.wrapping_add(self.state[at]);
            let other = usize::from(self.other);
            self.state.swap(at, other);
            byte ^ self.state[usize::from(self.state[at].wrapping_add(self.state[other]))]
        };
        bytes.iter().map(one).collect()
    }
}
