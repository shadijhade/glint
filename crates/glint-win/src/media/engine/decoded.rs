//! A sound that something other than Windows decodes, for Media Foundation to read: a WAV file that is on no disk, whose
//! samples are decoded as they are read.

#![expect(
    clippy::inline_always,
    reason = "windows-rs' #[implement] adds #[inline(always)] helpers, spanned to the interface named here"
)]

use std::ffi::c_void;
use std::io::{self, Read, Seek, SeekFrom};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use windows::Win32::Foundation::{E_NOTIMPL, S_FALSE, S_OK, STG_E_INVALIDPOINTER, STG_E_READFAULT};
use windows::Win32::System::Com::{
    ISequentialStream_Impl, IStream, IStream_Impl, LOCKTYPE, STATFLAG, STATSTG, STGC, STGTY_STREAM, STREAM_SEEK,
    STREAM_SEEK_CUR, STREAM_SEEK_END, STREAM_SEEK_SET,
};
use windows::core::{HRESULT, Ref, implement};

/// Decodes the sound of a video that Windows has no decoder for.
pub trait Decoder: Send {
    /// How long the video plays.
    fn length(&self) -> Duration;

    /// The sound from `at` on, by the clock that Windows plays the video by: `rate` samples a second for the left and as
    /// many for the right, in turn, of 16 bits each. It ends where the video's sound does. Letting go of it stops the
    /// decoding.
    ///
    /// # Errors
    ///
    /// When the decoding can't be started.
    fn decode(&self, at: Duration, rate: u32) -> io::Result<Box<dyn Read + Send>>;
}

/// The bytes before the samples.
const HEAD: u64 = 44;
/// The bytes of a sample for the left and one for the right.
const PAIR: u64 = 4;
/// The most bytes that the samples may have: a WAV file says its size in 32 bits.
const MOST: u64 = (1 << 32) - HEAD;
/// The samples a second: the first of these with which the whole sound is no more than [`MOST`]. That is 6 hours for the
/// first of them.
const RATES: [u32; 3] = [48_000, 24_000, 12_000];
/// How far on the sound is decoded up to where it is read next. For more, the decoding is started again from there.
const NEAR: u64 = 5;

/// The WAV file.
pub(super) struct Wav {
    decoder: Box<dyn Decoder>,
    rate: u32,
    /// The bytes of all its samples.
    samples: u64,
    /// Where it is read next.
    at: u64,
    /// What is being decoded, and which byte of the samples it gives next.
    decoding: Option<(Box<dyn Read + Send>, u64)>,
    /// What was read last, and where: Windows reads the beginning twice.
    last: (u64, Vec<u8>),
}

impl Wav {
    /// The file of what `decoder` gives, whose beginning is decoded now.
    ///
    /// # Errors
    ///
    /// When it can't be decoded, or there is nothing.
    pub(super) fn new(decoder: Box<dyn Decoder>) -> io::Result<Self> {
        let length = decoder.length();
        let whole = |rate| bytes_in(length, rate);
        let rate = RATES.into_iter().find(|rate| whole(*rate) <= MOST);
        let rate = rate.unwrap_or(RATES[RATES.len() - 1]);
        let mut decoding = decoder.decode(Duration::ZERO, rate)?;
        let mut first = [0; 1];
        decoding.read_exact(&mut first)?;
        Ok(Self {
            decoder,
            rate,
            samples: whole(rate).min(MOST),
            at: 0,
            decoding: Some((Box::new(io::Cursor::new(first).chain(decoding)), 0)),
            last: (0, Vec::new()),
        })
    }

    /// The bytes of all of it.
    fn len(&self) -> u64 {
        HEAD + self.samples
    }

    /// What is before the samples: that they are PCM of 16 bits, for the left and the right, and how many there are.
    fn head(&self) -> Vec<u8> {
        let size = |bytes: u64| u32::try_from(bytes).unwrap_or(u32::MAX).to_le_bytes();
        [
            b"RIFF".as_slice(),
            &size(self.len() - 8),
            b"WAVEfmt ",
            &size(16),
            &1u16.to_le_bytes(),
            &2u16.to_le_bytes(),
            &self.rate.to_le_bytes(),
            &size(u64::from(self.rate) * PAIR),
            &4u16.to_le_bytes(),
            &16u16.to_le_bytes(),
            b"data",
            &size(self.samples),
        ]
        .concat()
    }

    /// Fills `into` with what is at `self.at`.
    ///
    /// # Errors
    ///
    /// When the sound can't be decoded.
    fn fill(&mut self, into: &mut [u8]) -> io::Result<()> {
        let head = self.head().split_off(glint_num::usize_from_u64(self.at.min(HEAD)));
        let (first, rest) = into.split_at_mut(head.len().min(into.len()));
        first.copy_from_slice(&head[..first.len()]);
        if rest.is_empty() {
            return Ok(());
        }
        self.decode(self.at.saturating_sub(HEAD), rest)
    }

    /// Fills `into` with the samples from the byte `from` of them on. After the sound's end there is silence.
    ///
    /// # Errors
    ///
    /// When the sound can't be decoded.
    fn decode(&mut self, from: u64, mut into: &mut [u8]) -> io::Result<()> {
        let near = u64::from(self.rate) * PAIR * NEAR;
        let is_near = |next: u64| from.checked_sub(next).is_some_and(|on| on <= near);
        if !self.decoding.as_ref().is_some_and(|(_, next)| is_near(*next)) {
            // The one before has stopped when the next begins.
            self.decoding = None;
            let pairs = from / PAIR;
            let decoding = self.decoder.decode(time_of(pairs, self.rate), self.rate)?;
            self.decoding = Some((decoding, pairs * PAIR));
        }
        let Some((decoding, next)) = &mut self.decoding else {
            return Ok(());
        };
        io::copy(&mut decoding.by_ref().take(from - *next), &mut io::sink())?;
        let len = into.len() as u64;
        *next = from + len;
        io::copy(&mut decoding.by_ref().take(len), &mut into)?;
        // What wasn't filled.
        into.fill(0);
        Ok(())
    }

    /// It, for Media Foundation to read.
    pub(super) fn into_stream(self) -> IStream {
        Stream {
            len: self.len(),
            wav: Mutex::new(self),
        }
        .into()
    }
}

/// The bytes of the samples of `length`, at `rate` a second.
fn bytes_in(length: Duration, rate: u32) -> u64 {
    let pairs = (length.as_nanos() * u128::from(rate)).div_ceil(1_000_000_000);
    u64::try_from(pairs).map_or(u64::MAX, |pairs| pairs.saturating_mul(PAIR))
}

/// When the sample `at` comes, of those that come `rate` a second.
fn time_of(at: u64, rate: u32) -> Duration {
    let rate = u64::from(rate);
    Duration::from_secs(at / rate) + Duration::from_nanos(at % rate * 1_000_000_000 / rate)
}

impl Read for Wav {
    /// Fills all of `into`, unless the file ends before.
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        let left = glint_num::usize_from_u64(self.len().saturating_sub(self.at));
        let len = into.len().min(left);
        let into = &mut into[..len];
        let (last, bytes) = &self.last;
        if *last == self.at && bytes.len() == len {
            into.copy_from_slice(bytes);
        } else {
            self.fill(into)?;
            self.last = (self.at, into.to_vec());
        }
        self.at += len as u64;
        Ok(len)
    }
}

impl Seek for Wav {
    fn seek(&mut self, to: SeekFrom) -> io::Result<u64> {
        let (from, by) = match to {
            SeekFrom::Start(at) => (at, 0),
            SeekFrom::Current(by) => (self.at, by),
            SeekFrom::End(by) => (self.len(), by),
        };
        self.at = from.checked_add_signed(by).ok_or(io::ErrorKind::InvalidInput)?;
        Ok(self.at)
    }
}

/// A [`Wav`] as COM reads a file.
#[implement(IStream)]
struct Stream {
    wav: Mutex<Wav>,
    len: u64,
}

impl Stream {
    fn wav(&self) -> MutexGuard<'_, Wav> {
        self.wav.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl ISequentialStream_Impl for Stream_Impl {
    fn Read(&self, into: *mut c_void, len: u32, read: *mut u32) -> HRESULT {
        if into.is_null() {
            return STG_E_INVALIDPOINTER;
        }
        let into = into.cast::<u8>();
        let wanted = len as usize;
        // SAFETY: the caller has `len` bytes at `into`, which are its own and which this may write until it returns. They
        // are zeroed before the slice of them is made.
        let into = unsafe {
            into.write_bytes(0, wanted);
            std::slice::from_raw_parts_mut(into, wanted)
        };
        let Ok(filled) = self.wav().read(into) else {
            return STG_E_READFAULT;
        };
        if !read.is_null() {
            // SAFETY: the caller has a `u32` there, which this may write until it returns.
            unsafe { read.write(u32::try_from(filled).unwrap_or(u32::MAX)) };
        }
        if filled == wanted { S_OK } else { S_FALSE }
    }

    fn Write(&self, _: *const c_void, _: u32, _: *mut u32) -> HRESULT {
        E_NOTIMPL
    }
}

impl IStream_Impl for Stream_Impl {
    fn Seek(&self, by: i64, from: STREAM_SEEK, now: *mut u64) -> windows::core::Result<()> {
        let to = match from {
            // From the start it is an unsigned number.
            STREAM_SEEK_SET => SeekFrom::Start(by.cast_unsigned()),
            STREAM_SEEK_CUR => SeekFrom::Current(by),
            STREAM_SEEK_END => SeekFrom::End(by),
            _ => return Err(STG_E_INVALIDPOINTER.into()),
        };
        let at = self.wav().seek(to)?;
        if !now.is_null() {
            // SAFETY: the caller has a `u64` there, which this may write until it returns.
            unsafe { now.write(at) };
        }
        Ok(())
    }

    fn SetSize(&self, _: u64) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn CopyTo(&self, _: Ref<IStream>, _: u64, _: *mut u64, _: *mut u64) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Commit(&self, _: &STGC) -> windows::core::Result<()> {
        Ok(())
    }

    fn Revert(&self) -> windows::core::Result<()> {
        Ok(())
    }

    fn LockRegion(&self, _: u64, _: u64, _: &LOCKTYPE) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn UnlockRegion(&self, _: u64, _: u64, _: u32) -> windows::core::Result<()> {
        Err(E_NOTIMPL.into())
    }

    fn Stat(&self, stat: *mut STATSTG, _: &STATFLAG) -> windows::core::Result<()> {
        if stat.is_null() {
            return Err(STG_E_INVALIDPOINTER.into());
        }
        let what = STATSTG {
            r#type: STGTY_STREAM.0.cast_unsigned(),
            cbSize: self.len,
            ..STATSTG::default()
        };
        // SAFETY: the caller has a `STATSTG` there, which this may write until it returns.
        unsafe { stat.write(what) };
        Ok(())
    }

    fn Clone(&self) -> windows::core::Result<IStream> {
        Err(E_NOTIMPL.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Arc;

    /// A decoder of a sound in which each sample is the number of its pair, modulo 30,000, and what was asked of it.
    struct Counting {
        length: Duration,
        /// How many pairs the sound has.
        pairs: u64,
        asked: Arc<Mutex<Vec<Duration>>>,
    }

    impl Decoder for Counting {
        fn length(&self) -> Duration {
            self.length
        }

        fn decode(&self, at: Duration, rate: u32) -> io::Result<Box<dyn Read + Send>> {
            self.asked.lock().expect("the times").push(at);
            let first = bytes_in(at, rate) / PAIR;
            let bytes: Vec<u8> = (first..self.pairs).flat_map(pair).collect();
            Ok(Box::new(io::Cursor::new(bytes)))
        }
    }

    fn pair(at: u64) -> [u8; 4] {
        let sample = u16::try_from(at % 30_000).expect("below 30,000").to_le_bytes();
        [sample[0], sample[1], sample[0], sample[1]]
    }

    /// A sound of `pairs` pairs in a video of `seconds`, and the times it was asked for.
    fn wav(seconds: u64, pairs: u64) -> (Wav, Arc<Mutex<Vec<Duration>>>) {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let counting = Counting {
            length: Duration::from_secs(seconds),
            pairs,
            asked: asked.clone(),
        };
        (Wav::new(Box::new(counting)).expect("it is decoded"), asked)
    }

    fn read(wav: &mut Wav, len: usize) -> Vec<u8> {
        let mut bytes = vec![7; len];
        let filled = wav.read(&mut bytes).expect("it is read");
        bytes.truncate(filled);
        bytes
    }

    #[test]
    fn it_is_a_wav_file_with_the_sound_in_it_and_silence_to_the_videos_end() {
        let (mut wav, asked) = wav(2, 48_000);
        let whole = read(&mut wav, 1 << 20);
        assert_eq!(whole.len(), 44 + 2 * 48_000 * 4);
        let (head, samples) = whole.split_at(44);
        assert_eq!(&head[..4], b"RIFF");
        assert_eq!(head[4..8], u32::try_from(whole.len() - 8).unwrap().to_le_bytes());
        assert_eq!(head[24..28], 48_000u32.to_le_bytes());
        assert_eq!(head[40..], u32::try_from(samples.len()).unwrap().to_le_bytes());
        let (sound, silence) = samples.split_at(48_000 * 4);
        assert!(sound.iter().copied().eq((0..48_000).flat_map(pair)));
        assert!(silence.iter().all(|byte| *byte == 0));
        assert_eq!(*asked.lock().unwrap(), [Duration::ZERO]);
    }

    #[test]
    fn it_reads_the_same_in_pieces_and_is_decoded_once() {
        let whole = read(&mut wav(2, 96_000).0, 1 << 20);
        let (mut wav, asked) = wav(2, 96_000);
        let mut pieces = Vec::new();
        // Windows reads the head alone first, and the first block twice.
        assert_eq!(read(&mut wav, 16), whole[..16]);
        wav.seek(SeekFrom::Start(0)).unwrap();
        assert_eq!(read(&mut wav, 1001), whole[..1001]);
        wav.seek(SeekFrom::Start(0)).unwrap();
        loop {
            let piece = read(&mut wav, 1001);
            if piece.is_empty() {
                break;
            }
            pieces.extend(piece);
        }
        assert!(pieces == whole, "the pieces are the whole");
        assert_eq!(*asked.lock().unwrap(), [Duration::ZERO]);
    }

    #[test]
    fn it_is_decoded_again_from_where_it_is_read_unless_that_is_near() {
        let (mut wav, asked) = wav(60, 60 * 48_000);
        let second = 48_000 * PAIR;
        let mut at = |second_: u64| {
            wav.seek(SeekFrom::Start(HEAD + second_ * second)).unwrap();
            read(&mut wav, 8) == [pair(second_ * 48_000), pair(second_ * 48_000 + 1)].concat()
        };
        assert!([0, 4, 40, 10, 12].map(&mut at).into_iter().all(|right| right));
        assert_eq!(*asked.lock().unwrap(), [0, 40, 10].map(Duration::from_secs));
    }

    /// A read may begin at any byte. The decoder is asked for whole pairs of samples.
    #[test]
    fn a_read_in_the_middle_of_a_sample_is_right() {
        let (mut wav, _) = wav(60, 60 * 48_000);
        wav.seek(SeekFrom::Start(HEAD + 48_000 * PAIR * 30 + 3)).unwrap();
        let expected = [&pair(48_000 * 30)[3..], &pair(48_000 * 30 + 1)].concat();
        assert_eq!(read(&mut wav, 5), expected);
    }

    #[test]
    fn a_decoder_that_gives_nothing_is_an_error_and_a_sound_that_ends_early_is_not() {
        let nothing = Counting {
            length: Duration::from_secs(2),
            pairs: 0,
            asked: Arc::default(),
        };
        let error = Wav::new(Box::new(nothing)).err().map(|error| error.kind());
        assert_eq!(error, Some(io::ErrorKind::UnexpectedEof));
        let (mut short, _) = wav(60, 100);
        read(&mut short, 1000);
        short.seek(SeekFrom::Start(HEAD + 48_000 * PAIR * 50)).unwrap();
        assert_eq!(read(&mut short, 100), [0; 100]);
    }

    /// Windows reads no WAV file of more than 4 GB.
    #[test]
    fn a_long_sound_has_fewer_samples_a_second() {
        let of = |hours: u64| {
            let (wav, _) = wav(hours * 3600, 1);
            assert!(wav.len() <= 1 << 32, "{hours} hours");
            (wav.rate, wav.samples / PAIR / u64::from(wav.rate) / 3600)
        };
        assert_eq!(of(2), (48_000, 2));
        assert_eq!(of(6), (48_000, 6));
        assert_eq!(of(7), (24_000, 7));
        assert_eq!(of(24), (12_000, 24));
        assert_eq!(of(100), (12_000, 24), "the rest is silent");
    }
}
