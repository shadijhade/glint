//! What the bytes of a stream are packed with, and how they are unpacked. What packs only pictures (JPEG, fax and the like) stays
//! as it is.

use super::lzw::lzw_unpacked;
use super::objects::place_in;
use super::parse::digit_of;
use super::stream::Stream;
use super::value::{Dict, Name, Value, list, name, number_in};
use crate::bytes::{part, rest};
use glint_num::saturating_usize;
use glint_plugin::fault::Done;
use glint_plugin::unpack::{Wrapped, unpack as inflate};
use miniz_oxide::deflate::compress_to_vec_zlib;

/// One of the filters of a stream.
#[derive(Clone, Debug)]
pub struct Filter {
    /// What it is called.
    pub name: Name,
    /// What else there is to know, such as how a row of a picture was calculated from the one above it.
    pub options: Option<Dict>,
}

impl Filter {
    /// Whether it is called this.
    #[must_use]
    pub fn is(&self, name: &str) -> bool {
        *self.name == *name.as_bytes()
    }
}

/// The most bytes that are unpacked of a stream. A small file can hold more than there is memory for.
const MOST: usize = 256 << 20;

/// Whether there can be more than these `bytes` of a filter. What is made of them would look as if it were all. Flate stops before
/// the block that would go too far, which can have 65,535 bytes.
#[must_use]
pub const fn is_cut_off(bytes: &[u8]) -> bool {
    bytes.len() > MOST - 65_536
}

/// The filter that packs best what isn't a picture.
const BEST: &str = "FlateDecode";

/// How hard it is tried to pack something tightly, from 0 to 10.
const LEVEL: u8 = 6;

/// The short names that are meant for pictures inside a page. Some programs use them everywhere.
const SHORT: [(&str, &str); 7] = [
    ("Fl", "FlateDecode"),
    ("LZW", "LZWDecode"),
    ("AHx", "ASCIIHexDecode"),
    ("A85", "ASCII85Decode"),
    ("RL", "RunLengthDecode"),
    ("DCT", "DCTDecode"),
    ("CCF", "CCITTFaxDecode"),
];

/// Whether what a filter has packed can be unpacked here.
fn is_undone(name: &[u8]) -> bool {
    let known: [&[u8]; 6] = [
        b"FlateDecode",
        b"LZWDecode",
        b"ASCIIHexDecode",
        b"ASCII85Decode",
        b"RunLengthDecode",
        b"Crypt",
    ];
    known.contains(&name)
}

/// What undoes a filter. It gives nothing when that can't be done, or not with these options.
fn undone(filter: &Filter, bytes: &[u8]) -> Done<Option<Vec<u8>>> {
    let options = filter.options.as_ref();
    Ok(match &*filter.name {
        b"FlateDecode" => without_prediction(inflated(bytes), options)?,
        b"LZWDecode" => {
            let early = number_in(options, "EarlyChange")?.unwrap_or(1.0);
            without_prediction(lzw_unpacked(bytes, saturating_usize(early), MOST), options)?
        }
        b"ASCIIHexDecode" => Some(from_hex(bytes)),
        b"ASCII85Decode" => Some(from_ascii85(bytes)),
        b"RunLengthDecode" => Some(from_runs(bytes)),
        // The file's own lock, which is open when the bytes come here.
        b"Crypt" => Some(bytes.to_vec()),
        _ => None,
    })
}

/// The filters of a stream, in the order in which they are undone.
pub fn filters_of(dict: &Dict) -> Done<Vec<Filter>> {
    let (named, options) = (dict.value("Filter").resolved()?, dict.value("DecodeParms").resolved()?);
    let mut filters = Vec::new();
    for named in each_of(&named) {
        let Value::Name(own) = named.resolved()? else { continue };
        let options = match &options {
            Value::List(all) => all.get(filters.len()),
            one => Some(one),
        };
        let long = SHORT.iter().find(|(short, _)| *own == *short.as_bytes());
        filters.push(Filter {
            name: long.map_or(own, |(_, long)| long.as_bytes().into()),
            options: options.map_or(Ok(None), Value::dict)?,
        });
    }
    Ok(filters)
}

fn each_of(value: &Value) -> &[Value] {
    match value {
        Value::List(list) => list,
        one => std::slice::from_ref(one),
    }
}

/// What is in `stream`, and the filters that are left of it: the first that can't be undone, or that it `keeps`, and those behind
/// it.
pub fn unpack(stream: &Stream, keeps: Option<&str>) -> Done<(Vec<u8>, Vec<Filter>)> {
    let (mut bytes, mut filters) = (stream.bytes()?, filters_of(&stream.dict)?);
    for at in 0..filters.len() {
        let filter = &filters[at];
        let is_left = keeps.is_some_and(|keeps| filter.is(keeps)) || (at > 0 && is_cut_off(&bytes));
        let plain = if is_left { None } else { undone(filter, &bytes)? };
        let Some(plain) = plain else {
            return Ok((bytes, filters.split_off(at)));
        };
        bytes = plain;
    }
    Ok((bytes, Vec::new()))
}

/// What is in `stream`, when nothing is left of its filters.
pub fn unpacked(stream: &Stream) -> Done<Option<Vec<u8>>> {
    let (bytes, left) = unpack(stream, None)?;
    Ok(left.is_empty().then_some(bytes))
}

/// `stream` in a better way, for one that isn't packed at all, or as it was usual before there was Flate, or written with the letters
/// of a text. There is nothing when it is packed well already.
pub fn repacked(stream: &Stream) -> Done<Option<Stream>> {
    let filters = filters_of(&stream.dict)?;
    if filters
        .first()
        .is_some_and(|first| first.is(BEST) || !is_undone(&first.name))
    {
        return Ok(None);
    }
    let (bytes, left) = unpack(stream, Some(BEST))?;
    if is_cut_off(&bytes) {
        return Ok(None);
    }
    let (named, options) = if left.is_empty() {
        (Value::Null, Value::Null)
    } else {
        let options = left
            .iter()
            .map(|filter| filter.options.clone().map_or(Value::Null, Value::Dict));
        let named = left.iter().map(|filter| Value::Name(filter.name.clone()));
        (list(named.collect()), list(options.collect()))
    };
    let dict = stream
        .dict
        .and(&Dict::with([("Filter", named), ("DecodeParms", options)]));
    let better = if left.is_empty() {
        packed(dict, bytes)
    } else {
        Stream::of(dict, bytes)
    };
    Ok((better.size()? < stream.size()?).then_some(better))
}

/// `bytes` as a stream that is packed, if that makes it smaller.
#[must_use]
pub fn packed(dict: Dict, bytes: Vec<u8>) -> Stream {
    let packed = deflated(&bytes);
    if packed.len() >= bytes.len() {
        return Stream::of(dict, bytes);
    }
    Stream::of(dict.and(&Dict::with([("Filter", name(BEST))])), packed)
}

/// `bytes` packed as tightly as Flate does it in a short time.
#[must_use]
pub fn deflated(bytes: &[u8]) -> Vec<u8> {
    compress_to_vec_zlib(bytes, LEVEL)
}

/// What was deflated. Of a stream that is broken or cut off, it is what comes before that.
#[must_use]
pub fn inflated(bytes: &[u8]) -> Vec<u8> {
    // Without the two bytes before the data and the sum behind it, as many a program gets those wrong.
    inflate(rest(bytes, 2), Wrapped::Raw, MOST).bytes
}

/// Undoes that each value was written as the difference to those beside or above it, which packs better.
fn without_prediction(bytes: Vec<u8>, options: Option<&Dict>) -> Done<Option<Vec<u8>>> {
    let number = |key: &str, usual: f64| Ok::<_, glint_plugin::fault::Fault>(number_in(options, key)?.unwrap_or(usual));
    let predictor = number("Predictor", 1.0)?;
    if predictor < 2.0 {
        return Ok(Some(bytes));
    }
    let (colors, bits, columns) = (
        number("Colors", 1.0)?,
        number("BitsPerComponent", 8.0)?,
        number("Columns", 1.0)?,
    );
    let width = place_in((colors * bits * columns / 8.0).ceil()).filter(|width| *width > 0);
    let pixel = place_in((colors * bits / 8.0).ceil());
    let (Some(width), Some(pixel)) = (width, pixel) else {
        return Ok(None);
    };
    if is_cut_off(&bytes) {
        return Ok(None);
    }
    if predictor >= 10.0 {
        return Ok(Some(without_png_filters(&bytes, width, pixel)));
    }
    // The way of TIFF. With any other size of the values nobody has seen it in a PDF.
    if bits.to_bits() != 8.0_f64.to_bits() {
        return Ok(None);
    }
    let mut plain = bytes;
    for row in plain.chunks_mut(width) {
        for at in pixel.max(1)..row.len() {
            row[at] = row[at].wrapping_add(row[at - pixel]);
        }
    }
    Ok(Some(plain))
}

/// Undoes the filters of PNG: before each row there is the number of the one that it has.
#[must_use]
pub fn without_png_filters(bytes: &[u8], width: usize, pixel: usize) -> Vec<u8> {
    // A file can say that its rows are longer than all that there is.
    let width = width.min(bytes.len());
    let mut plain: Vec<u8> = Vec::with_capacity(bytes.len());
    let mut above = vec![0; width];
    for row in bytes.chunks(width + 1) {
        let Some((filter, row)) = row.split_first() else { break };
        let begin = plain.len();
        plain.extend_from_slice(row);
        let own = &mut plain[begin..];
        for at in 0..own.len() {
            let left = if at >= pixel && pixel > 0 { own[at - pixel] } else { 0 };
            let corner = if at >= pixel { above[at - pixel] } else { 0 };
            own[at] = own[at].wrapping_add(predicted(*filter, left, above[at], corner));
        }
        above.clear();
        above.extend_from_slice(own);
        above.resize(width, 0);
    }
    plain
}

/// The opposite: `plain` with the filter for each row that `filters` has, and its number before the row.
#[must_use]
pub fn with_png_filters(plain: &[u8], width: usize, pixel: usize, filters: &[u8]) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(plain.len() + filters.len());
    let nothing = vec![0; width];
    let mut above: &[u8] = &nothing;
    for (row, filter) in plain.chunks_exact(width).zip(filters) {
        bytes.push(*filter);
        for at in 0..width {
            let (left, corner) = if at >= pixel {
                (row[at - pixel], above[at - pixel])
            } else {
                (0, 0)
            };
            bytes.push(row[at].wrapping_sub(predicted(*filter, left, above[at], corner)));
        }
        above = row;
    }
    bytes
}

/// What a filter of PNG takes a value for, by those to its left, above it, and above that to the left.
fn predicted(filter: u8, left: u8, above: u8, corner: u8) -> u8 {
    match filter {
        1 => left,
        2 => above,
        3 => left.midpoint(above),
        4 => {
            let [to_left, to_above] = [above.abs_diff(corner), left.abs_diff(corner)].map(i16::from);
            let to_corner = (i16::from(left) + i16::from(above) - 2 * i16::from(corner)).abs();
            if to_left <= to_above && to_left <= to_corner {
                left
            } else if to_above <= to_corner {
                above
            } else {
                corner
            }
        }
        _ => 0,
    }
}

/// The bytes up to the first `sign`, or all of them.
fn up_to(sign: u8, bytes: &[u8]) -> &[u8] {
    part(bytes, 0, memchr::memchr(sign, bytes).unwrap_or(bytes.len()))
}

/// Undoes that each byte is two digits. The last one can be missing. It is 0 then.
fn from_hex(bytes: &[u8]) -> Vec<u8> {
    let digits: Vec<u8> = up_to(b'>', bytes).iter().filter_map(|byte| digit_of(*byte)).collect();
    digits
        .chunks(2)
        .map(|pair| pair.first().unwrap_or(&0) * 16 + pair.get(1).unwrap_or(&0))
        .collect()
}

/// Undoes that each four bytes are five characters from `!` to `u`, or a single `z` when they are all 0.
fn from_ascii85(bytes: &[u8]) -> Vec<u8> {
    let (mut plain, mut number, mut count) = (Vec::new(), 0_u64, 0);
    let mut take = |digit: u8, plain: &mut Vec<u8>| {
        number = number * 85 + u64::from(digit);
        count += 1;
        if count == 5 {
            let [.., a, b, c, d] = number.to_be_bytes();
            plain.extend([a, b, c, d]);
            (number, count) = (0, 0);
        }
        count
    };
    let mut left = 0;
    for byte in up_to(b'~', bytes) {
        if plain.len() >= MOST {
            return plain;
        }
        match byte {
            b'z' => {
                for _ in 0..5 {
                    left = take(0, &mut plain);
                }
            }
            b'!'..=b'u' => left = take(byte - b'!', &mut plain),
            _ => {}
        }
    }
    // The last five can be fewer. It is as if `u` came behind them, which gives so many bytes too many.
    let missing = if left > 0 && plain.len() < MOST { 5 - left } else { 0 };
    for _ in 0..missing {
        take(b'u' - b'!', &mut plain);
    }
    plain.truncate(plain.len() - missing);
    plain
}

/// Undoes runs: a length, and behind it either so many bytes or a single one that is there so many times.
fn from_runs(bytes: &[u8]) -> Vec<u8> {
    let (mut plain, mut left) = (Vec::new(), bytes);
    while let Some((&length, behind)) = left.split_first()
        && length != 128
        && plain.len() < MOST
    {
        let length = usize::from(length);
        if length > 128 {
            let (byte, behind) = behind
                .split_first()
                .map_or((0, behind), |(byte, behind)| (*byte, behind));
            plain.resize(plain.len() + 257 - length, byte);
            left = behind;
        } else {
            plain.extend_from_slice(part(behind, 0, length + 1));
            left = rest(behind, length + 1);
        }
    }
    plain.truncate(MOST);
    plain
}
