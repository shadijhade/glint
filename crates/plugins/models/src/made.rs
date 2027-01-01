//! Models that the tests make up.

use glint_num::nearest_f32;
use glint_plugin::unpack::crc32;

/// A triangle by its corners. It is seen from where these go around against the clock.
pub(crate) type Triangle = [[f64; 3]; 3];

/// The 12 triangles of a box with these sides, seen from outside. The corner with the lowest numbers is `at` this place.
pub(crate) fn box_at(sides: [f64; 3], at: [f64; 3]) -> Vec<Triangle> {
    const SIDES: [[usize; 4]; 6] = [
        [0, 2, 3, 1],
        [4, 5, 7, 6],
        [0, 1, 5, 4],
        [2, 6, 7, 3],
        [0, 4, 6, 2],
        [1, 3, 7, 5],
    ];
    let corner = |bits: usize| {
        std::array::from_fn(|along| {
            let is_far = (bits >> along) & 1 == 1;
            at[along] + if is_far { sides[along] } else { 0.0 }
        })
    };
    let triangles = SIDES.iter().flat_map(|side| {
        let [a, b, c, d] = side.map(corner);
        [[a, b, c], [a, c, d]]
    });
    triangles.collect()
}

/// The same in the corner of everything.
pub(crate) fn box_of(sides: [f64; 3]) -> Vec<Triangle> {
    box_at(sides, [0.0; 3])
}

/// The triangles but those with these numbers.
pub(crate) fn without(triangles: &[Triangle], numbers: &[usize]) -> Vec<Triangle> {
    let all = triangles.iter().enumerate();
    all.filter(|(number, _)| !numbers.contains(number))
        .map(|(_, triangle)| *triangle)
        .collect()
}

/// The same triangle, seen from behind.
pub(crate) fn turned([a, b, c]: Triangle) -> Triangle {
    [a, c, b]
}

/// A binary STL with these triangles.
pub(crate) fn stl_of(triangles: &[Triangle]) -> Vec<u8> {
    let mut bytes = vec![0; 80];
    bytes.extend(u32::try_from(triangles.len()).unwrap_or_default().to_le_bytes());
    for triangle in triangles {
        // In front of the points is where the triangle faces, which nobody reads, and behind them is nothing.
        bytes.extend([0; 12]);
        let along = triangle.as_flattened().iter();
        bytes.extend(along.flat_map(|along| nearest_f32(*along).to_le_bytes()));
        bytes.extend([0; 2]);
    }
    bytes
}

/// The lines that these triangles have in an OBJ. The `color` stands behind each point.
pub(crate) fn obj_lines(triangles: &[Triangle], color: &str) -> String {
    let lines = triangles.iter().map(|triangle| {
        let points = triangle.iter().map(|[x, y, z]| format!("v {x} {y} {z} {color}\n"));
        format!("{}f -3 -2 -1\n", points.collect::<String>())
    });
    lines.collect()
}

/// A cloud of a red point and a blue one.
pub(crate) const CLOUD: &str = "ply\nformat ascii 1.0\nelement vertex 2\nproperty float x\nproperty float y\n\
    property float z\nproperty uchar red\nproperty uchar green\nproperty uchar blue\nend_header\n0 0 0 255 0 0\n1 1 1 0 0 255\n";

/// A ZIP with these files, which aren't packed.
pub(crate) fn zipped(files: &[(&str, &[u8])]) -> Vec<u8> {
    let long = |number: usize| u32::try_from(number).unwrap_or_default().to_le_bytes();
    let short = |number: usize| u16::try_from(number).unwrap_or_default().to_le_bytes();
    let (mut bytes, mut list) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let size = long(data.len());
        let about = [
            &[0; 8][..],
            &crc32(data).to_le_bytes(),
            &size,
            &size,
            &short(name.len()),
            &[0; 2],
        ]
        .concat();
        list.extend(
            [
                b"PK\x01\x02\x14\0\x14\0",
                &about[..],
                &[0; 10],
                &long(bytes.len()),
                name.as_bytes(),
            ]
            .concat(),
        );
        bytes.extend([b"PK\x03\x04\x14\0", &about[..], name.as_bytes(), data].concat());
    }
    let count = short(files.len());
    let end = [
        &b"PK\x05\x06\0\0\0\0"[..],
        &count,
        &count,
        &long(list.len()),
        &long(bytes.len()),
        &[0; 2],
    ]
    .concat();
    [bytes, list, end].concat()
}

/// Bytes as Base64, as slicers write their pictures.
pub(crate) fn base64(bytes: &[u8]) -> String {
    const SIGNS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let groups = bytes.chunks(3).flat_map(|group| {
        let whole = (0..3).fold(0, |sum, at| {
            (sum << 8) | usize::from(group.get(at).copied().unwrap_or_default())
        });
        let signs = [18, 12, 6, 0].map(|bits| char::from(SIGNS[(whole >> bits) & 63]));
        let count = group.len() + 1;
        signs
            .into_iter()
            .enumerate()
            .map(move |(at, sign)| if at < count { sign } else { '=' })
    });
    groups.collect()
}
