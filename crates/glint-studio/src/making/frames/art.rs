//! The drawings of the ready frames. Each is one corner and the edge after it, four times round.

use super::{Drawn, On, Ready};
use crate::english;

/// All of a small drawing, for a ground that has square corners.
const SQUARE: &str = "M0 0h48v48H0z";

/// One without anything in it, to begin with.
const LARGE: Drawn = Drawn {
    side: 96.0,
    begins: 28.0,
    quarter: "",
    is_repeated: false,
    along: None,
    whole: "",
};

/// The same for what is as low as a row.
const SMALL: Drawn = Drawn {
    side: 48.0,
    begins: 12.0,
    ..LARGE
};

/// All that are ready.
pub static FRAMES: [Ready; 17] = [
    Ready {
        id: "brass",
        // For translators: a frame: a thin line with plain corners of metal.
        label: english!("Brass corners"),
        corners: "square",
        large: Drawn {
            quarter: "<path d='M28 2.5h40' fill='none' stroke='@color' stroke-opacity='.45'/>\
                      <path d='M3 28V3h25' fill='none' stroke='@color' stroke-width='3'/>\
                      <path d='M7 7h7l-7 7z' fill='@color'/>",
            ..LARGE
        },
        small: Some(Drawn {
            quarter: "<path d='M12 1h24' fill='none' stroke='@color' stroke-opacity='.45'/>\
                      <path d='M1.25 12V1.25H12' fill='none' stroke='@color' stroke-width='2.5'/>",
            ..SMALL
        }),
        ground: SQUARE,
    },
    Ready {
        id: "stitches",
        // For translators: a frame: a seam as on leather.
        label: english!("Stitches"),
        corners: "soft",
        large: Drawn {
            begins: 16.0,
            quarter: "<path d='M5 11.5V11a6 6 0 0 1 6-6h.5' fill='none' stroke='@color' stroke-width='1.8' \
                      stroke-linecap='round'/>",
            is_repeated: true,
            along: Some((
                "<path d='M4 5h8' fill='none' stroke='@color' stroke-width='1.8' stroke-linecap='round'/>",
                16.0,
                On::Each,
            )),
            ..LARGE
        },
        small: Some(Drawn {
            begins: 8.0,
            quarter: "<path d='M3.5 6.6V6.5a3 3 0 0 1 3-3h.1' fill='none' stroke='@color' stroke-width='1.5' \
                      stroke-linecap='round'/>",
            is_repeated: true,
            along: Some((
                "<path d='M2 3.5h4' fill='none' stroke='@color' stroke-width='1.5' stroke-linecap='round'/>",
                8.0,
                On::Each,
            )),
            ..SMALL
        }),
        ground: "M6 0h36a6 6 0 0 1 6 6v36a6 6 0 0 1-6 6H6a6 6 0 0 1-6-6V6a6 6 0 0 1 6-6z",
    },
    Ready {
        id: "pixels",
        label: english!("Pixels"),
        corners: "soft",
        large: Drawn {
            begins: 16.0,
            quarter: "<path d='M12 0h72v4H12zM8 4h4v4H8zM4 8h4v4H4z' fill='@color'/>",
            ..LARGE
        },
        small: Some(Drawn {
            begins: 9.0,
            quarter: "<path d='M6 0h36v3H6zM3 3h3v3H3z' fill='@color'/>",
            ..SMALL
        }),
        ground: "M6 3h36v3h3v36h-3v3H6v-3H3V6h3z",
    },
    Ready {
        id: "deco",
        // For translators: a frame in the style of the 1920s.
        label: english!("Art Deco"),
        corners: "square",
        large: Drawn {
            quarter: "<path d='M2.5 28V15H9V9h6V2.5h53' fill='none' stroke='@color' stroke-width='1.5'/>\
                      <path d='M7 28v-8.5h6.5v-6h6V7H68' fill='none' stroke='@color' stroke-width='.8' \
                      stroke-opacity='.65'/>\
                      <path d='M1.75 1.75h4.5v4.5h-4.5z' fill='@color'/>",
            ..LARGE
        },
        small: Some(Drawn {
            quarter: "<path d='M1.25 12V6.5H6.5V1.25H36' fill='none' stroke='@color' stroke-width='1.25'/>\
                      <path d='M4 12V9.5h5.5V4H36' fill='none' stroke='@color' stroke-width='.7' \
                      stroke-opacity='.6'/>\
                      <path d='M.6.6h3v3h-3z' fill='@color'/>",
            ..SMALL
        }),
        ground: SQUARE,
    },
    Ready {
        id: "greek",
        // For translators: a frame: the band of lines with right angles that is known from Greek vases.
        label: english!("Greek key"),
        corners: "square",
        large: Drawn {
            side: 98.0,
            begins: 14.0,
            quarter: "<path d='M11 14v-3h3' fill='none' stroke='@color' stroke-width='1.5'/>\
                      <path d='M2.75 2.75h5v5h-5z' fill='none' stroke='@color' stroke-width='1.5'/>",
            is_repeated: true,
            along: Some((
                "<path d='M0 11h14M.75 11V2.75h9.5v5.5h-5V6h2.5' fill='none' stroke='@color' stroke-width='1.5'/>",
                14.0,
                On::Each,
            )),
            ..LARGE
        },
        small: None,
        ground: SQUARE,
    },
    Ready {
        id: "lace",
        label: english!("Lace"),
        corners: "slight",
        large: Drawn {
            begins: 12.0,
            quarter: "<circle cx='6' cy='6' r='5.2' fill='@color' fill-opacity='.18' stroke='@color' \
                      stroke-width='1.1'/><circle cx='6' cy='6' r='1.7' fill='@color'/>",
            is_repeated: true,
            along: Some((
                "<path d='M0 .8a6 6 0 0 0 12 0z' fill='@color' fill-opacity='.18' stroke='@color' \
                 stroke-width='1.1'/><circle cx='6' cy='3.6' r='1.1' fill='@color'/>",
                12.0,
                On::Each,
            )),
            ..LARGE
        },
        small: Some(Drawn {
            begins: 8.0,
            quarter: "<circle cx='4' cy='4' r='3.4' fill='@color' fill-opacity='.18' stroke='@color' \
                      stroke-width='.9'/><circle cx='4' cy='4' r='1.1' fill='@color'/>",
            is_repeated: true,
            along: Some((
                "<path d='M0 .6a4 4 0 0 0 8 0z' fill='@color' fill-opacity='.18' stroke='@color' \
                 stroke-width='.9'/><circle cx='4' cy='2.5' r='.75' fill='@color'/>",
                8.0,
                On::Each,
            )),
            ..SMALL
        }),
        ground: SQUARE,
    },
    Ready {
        id: "rivets",
        // For translators: a frame: a band of metal with rivets.
        label: english!("Rivets"),
        corners: "square",
        large: Drawn {
            begins: 16.0,
            quarter: "<path d='M0 0h96L86 10H10z' fill='@color' fill-opacity='.2'/>\
                      <path d='M0 .5h96M10 10h76' fill='none' stroke='@color' stroke-opacity='.65'/>\
                      <circle cx='5.5' cy='5.5' r='2.6' fill='@color'/>\
                      <circle cx='4.8' cy='4.8' r='.8' fill='@light' fill-opacity='.6'/>",
            is_repeated: true,
            along: Some((
                "<circle cx='8' cy='5.3' r='1.9' fill='@color'/>\
                 <circle cx='7.5' cy='4.8' r='.6' fill='@light' fill-opacity='.6'/>",
                16.0,
                On::Each,
            )),
            ..LARGE
        },
        small: Some(Drawn {
            begins: 8.0,
            quarter: "<path d='M0 0h48l-6 6H6z' fill='@color' fill-opacity='.2'/>\
                      <path d='M0 .4h48M6 6h36' fill='none' stroke='@color' stroke-width='.8' stroke-opacity='.65'/>\
                      <circle cx='3.2' cy='3.2' r='1.5' fill='@color'/>",
            is_repeated: true,
            along: Some(("<circle cx='4' cy='3.2' r='1.1' fill='@color'/>", 8.0, On::Each)),
            ..SMALL
        }),
        ground: SQUARE,
    },
    Ready {
        id: "film",
        // For translators: a frame: the band with holes of a film for a camera.
        label: english!("Strip of film"),
        corners: "square",
        large: Drawn {
            begins: 12.0,
            is_repeated: true,
            whole: "<path d='M0 0h96v10H0zM3 3v4h6V3zm12 0v4h6V3zm12 0v4h6V3zm12 0v4h6V3zm12 0v4h6V3zm12 0v4h6V3z\
                    m12 0v4h6V3zm12 0v4h6V3zM0 86h96v10H0zM3 89v4h6v-4zm12 0v4h6v-4zm12 0v4h6v-4zm12 0v4h6v-4z\
                    m12 0v4h6v-4zm12 0v4h6v-4zm12 0v4h6v-4zm12 0v4h6v-4z' fill='@color' fill-opacity='.85' \
                    fill-rule='evenodd'/>",
            ..LARGE
        },
        small: Some(Drawn {
            begins: 6.0,
            is_repeated: true,
            whole: "<path d='M0 0h48v5.5H0zM1.5 1.6v2.3h3V1.6zm6 0v2.3h3V1.6zm6 0v2.3h3V1.6zm6 0v2.3h3V1.6z\
                    m6 0v2.3h3V1.6zm6 0v2.3h3V1.6zm6 0v2.3h3V1.6zm6 0v2.3h3V1.6zM0 42.5h48V48H0zM1.5 44.1v2.3h3v-2.3z\
                    m6 0v2.3h3v-2.3zm6 0v2.3h3v-2.3zm6 0v2.3h3v-2.3zm6 0v2.3h3v-2.3zm6 0v2.3h3v-2.3zm6 0v2.3h3v-2.3z\
                    m6 0v2.3h3v-2.3z' fill='@color' fill-opacity='.85' fill-rule='evenodd'/>",
            ..SMALL
        }),
        ground: SQUARE,
    },
    Ready {
        id: "rope",
        label: english!("Rope"),
        corners: "slight",
        large: Drawn {
            begins: 12.0,
            quarter: "<circle cx='6.4' cy='6.4' r='5.2' fill='@color' fill-opacity='.22' stroke='@color' \
                      stroke-width='1.2'/><path d='M2.6 8.6C5 4.4 7.8 8.4 10.2 4.2' fill='none' stroke='@color' \
                      stroke-width='1.2' stroke-linecap='round'/>",
            is_repeated: true,
            along: Some((
                "<path d='M0 2.4C2 1.3 6 1.3 8 2.4v5.8C6 9.3 2 9.3 0 8.2z' fill='@color' fill-opacity='.22'/>\
                 <path d='M0 2.4C2 1.3 6 1.3 8 2.4M0 8.2C2 9.3 6 9.3 8 8.2M.8 8.3C4 7.6 4 3 7.2 2.3' fill='none' \
                 stroke='@color' stroke-width='1.2' stroke-linecap='round'/>",
                8.0,
                On::Each,
            )),
            ..LARGE
        },
        small: Some(Drawn {
            begins: 9.0,
            quarter: "<circle cx='4.4' cy='4.4' r='3.6' fill='@color' fill-opacity='.22' stroke='@color' \
                      stroke-width='1'/><path d='M2 6C3.6 3 5.2 5.8 6.8 2.8' fill='none' stroke='@color' \
                      stroke-linecap='round'/>",
            is_repeated: true,
            along: Some((
                "<path d='M0 1.6C1.5.8 4.5.8 6 1.6v3.6c-1.5.8-4.5.8-6 0z' fill='@color' fill-opacity='.22'/>\
                 <path d='M0 1.6C1.5.8 4.5.8 6 1.6M0 5.2c1.5.8 4.5.8 6 0M.7 5.3C3 4.8 3 2 5.3 1.5' fill='none' \
                 stroke='@color' stroke-width='.9' stroke-linecap='round'/>",
                6.0,
                On::Each,
            )),
            ..SMALL
        }),
        ground: SQUARE,
    },
    Ready {
        id: "ivy",
        // For translators: a frame: the plant that grows on walls.
        label: english!("Ivy"),
        corners: "round",
        large: Drawn {
            quarter: "<path d='M4.5 28C4.5 12 12 4.5 28 4.5h40' fill='none' stroke='@green' stroke-width='1.4'/>\
                      <path d='M0 0C1.4-4.8 6-5.4 11-.8 6.4 4.4 2.4 4 0 0z' fill='@green' \
                      transform='translate(5 21) rotate(8)'/>\
                      <path d='M0 0C1.4-4.8 6-5.4 11-.8 6.4 4.4 2.4 4 0 0z' fill='@green' fill-opacity='.75' \
                      transform='translate(8.4 12.6) rotate(38) scale(1.15)'/>\
                      <path d='M0 0C1.4-4.8 6-5.4 11-.8 6.4 4.4 2.4 4 0 0z' fill='@green' \
                      transform='translate(18.5 5.6) rotate(74) scale(.9)'/>\
                      <path d='M0 0C1.4-4.8 6-5.4 11-.8 6.4 4.4 2.4 4 0 0z' fill='@green' fill-opacity='.85' \
                      transform='translate(8 12.6) rotate(-128) scale(.62)'/>",
            ..LARGE
        },
        small: Some(Drawn {
            quarter: "<path d='M2 12C2 5.4 5.4 2 12 2h24' fill='none' stroke='@green' stroke-width='1.1'/>\
                      <path d='M0 0C1.4-4.8 6-5.4 11-.8 6.4 4.4 2.4 4 0 0z' fill='@green' \
                      transform='translate(4.4 4.6) rotate(36) scale(.68)'/>",
            ..SMALL
        }),
        ground: "M12 1h24c7 0 11 4 11 11v24c0 7-4 11-11 11H12C5 47 1 43 1 36V12C1 5 5 1 12 1z",
    },
    Ready {
        id: "viewfinder",
        // For translators: a frame: the corners that are seen when one looks through a camera.
        label: english!("Viewfinder"),
        corners: "square",
        large: Drawn {
            quarter: "<path d='M3.5 21V5a1.5 1.5 0 0 1 1.5-1.5h16' fill='none' stroke='@color' stroke-width='2.2' \
                      stroke-linecap='round'/>",
            whole: "<circle cx='85' cy='11' r='2.6' fill='@red'/>",
            ..LARGE
        },
        small: Some(Drawn {
            quarter: "<path d='M2 9.5V3a1 1 0 0 1 1-1h6.5' fill='none' stroke='@color' stroke-width='1.8' \
                      stroke-linecap='round'/>",
            ..SMALL
        }),
        ground: "M2 2h44v44H2z",
    },
    Ready {
        id: "notebook",
        // For translators: a frame: the rings along the upper edge of a notebook.
        label: english!("Spiral notebook"),
        corners: "slight",
        large: Drawn {
            begins: 12.0,
            is_repeated: true,
            whole: "<path d='M5.5 0v96' fill='none' stroke='@red' stroke-opacity='.4'/>\
                    <path d='M8 9.3a2 2 0 1 0 0 .1zm12 0a2 2 0 1 0 0 .1zm12 0a2 2 0 1 0 0 .1zm12 0a2 2 0 1 0 0 .1z\
                    m12 0a2 2 0 1 0 0 .1zm12 0a2 2 0 1 0 0 .1zm12 0a2 2 0 1 0 0 .1zm12 0a2 2 0 1 0 0 .1z' \
                    fill='@text' fill-opacity='.32'/>\
                    <path d='M4.6 9.4C2 6 2.6 1 5.9 1 8 1 8.8 2.4 8.8 4m7.8 5.4C14 6 14.6 1 17.9 1 20 1 20.8 2.4 20.8 4\
                    m7.8 5.4C26 6 26.6 1 29.9 1 32 1 32.8 2.4 32.8 4m7.8 5.4C38 6 38.6 1 41.9 1 44 1 44.8 2.4 44.8 4\
                    m7.8 5.4C50 6 50.6 1 53.9 1 56 1 56.8 2.4 56.8 4m7.8 5.4C62 6 62.6 1 65.9 1 68 1 68.8 2.4 68.8 4\
                    m7.8 5.4C74 6 74.6 1 77.9 1 80 1 80.8 2.4 80.8 4m7.8 5.4C86 6 86.6 1 89.9 1 92 1 92.8 2.4 92.8 4' \
                    fill='none' stroke='@color' stroke-width='1.5' stroke-linecap='round'/>",
            ..LARGE
        },
        small: None,
        ground: SQUARE,
    },
    Ready {
        id: "circuit",
        // For translators: a frame: the lines that lead from one part to the next in a computer.
        label: english!("Circuit board"),
        corners: "soft",
        large: Drawn {
            quarter: "<path d='M4 28V15.5L15.5 4H68' fill='none' stroke='@color' stroke-width='1.5'/>\
                      <path d='M8.5 28V18l9.5-9.5h50' fill='none' stroke='@color' stroke-opacity='.45'/>\
                      <path d='M7 7l2.8 2.8' fill='none' stroke='@color' stroke-width='1.5'/>\
                      <circle cx='5.2' cy='5.2' r='2.4' fill='none' stroke='@color' stroke-width='1.6'/>\
                      <path d='M13.2 13.2l5 5' fill='none' stroke='@color' stroke-opacity='.45'/>\
                      <circle cx='19.6' cy='19.6' r='1.9' fill='none' stroke='@color' stroke-width='1.3'/>",
            ..LARGE
        },
        small: Some(Drawn {
            quarter: "<path d='M2 12V8.5L8.5 2H36' fill='none' stroke='@color' stroke-width='1.3'/>\
                      <path d='M3.4 3.4l1.9 1.9' fill='none' stroke='@color' stroke-width='1.2'/>\
                      <circle cx='2.6' cy='2.6' r='1.6' fill='@color'/>",
            ..SMALL
        }),
        ground: "M8.5 2h31L46 8.5v31L39.5 46h-31L2 39.5v-31z",
    },
    Ready {
        id: "neon",
        // For translators: a frame: a glass tube that glows.
        label: english!("Neon tube"),
        corners: "round",
        large: Drawn {
            quarter: "<path d='M5 28V15A10 10 0 0 1 15 5h53' fill='none' stroke='@color' stroke-width='9' \
                      stroke-opacity='.12'/>\
                      <path d='M5 28V15A10 10 0 0 1 15 5h53' fill='none' stroke='@color' stroke-width='5' \
                      stroke-opacity='.25'/>\
                      <path d='M5 28V15A10 10 0 0 1 15 5h53' fill='none' stroke='@color' stroke-width='1.8'/>",
            ..LARGE
        },
        small: Some(Drawn {
            quarter: "<path d='M3.5 12V9.5a6 6 0 0 1 6-6H36' fill='none' stroke='@color' stroke-width='6' \
                      stroke-opacity='.13'/>\
                      <path d='M3.5 12V9.5a6 6 0 0 1 6-6H36' fill='none' stroke='@color' stroke-width='3.4' \
                      stroke-opacity='.25'/>\
                      <path d='M3.5 12V9.5a6 6 0 0 1 6-6H36' fill='none' stroke='@color' stroke-width='1.4'/>",
            ..SMALL
        }),
        ground: "M9.5 3.5h29a6 6 0 0 1 6 6v29a6 6 0 0 1-6 6h-29a6 6 0 0 1-6-6v-29a6 6 0 0 1 6-6z",
    },
    Ready {
        id: "sketched",
        // For translators: a frame: lines drawn by hand that run over at the corners.
        label: english!("Sketched"),
        corners: "slight",
        large: Drawn {
            quarter: "<path d='M2.6 28C3.4 18 1.8 9 3.8 1M1 4.6C9 2.4 18 4.2 28 3.4L68 2.6' fill='none' \
                      stroke='@color' stroke-width='1.4' stroke-linecap='round'/>\
                      <path d='M6 28C5 19 6.4 11 5 3.4M3.2 6.6C11 5.2 19 6.6 28 5.4L68 6' fill='none' stroke='@color' \
                      stroke-width='.9' stroke-opacity='.6' stroke-linecap='round'/>",
            ..LARGE
        },
        small: Some(Drawn {
            quarter: "<path d='M1.9 12C2.4 8 1.4 4 2.6.7M.7 2.8C4 1.7 8 2.7 12 2.4L36 1.9' fill='none' \
                      stroke='@color' stroke-width='1.2' stroke-linecap='round'/>\
                      <path d='M3.8 12C3.4 8.4 4 5.4 3.4 2.6M2.4 4.4C6 3.4 9 4.4 12 3.6l24 .2' fill='none' \
                      stroke='@color' stroke-width='.7' stroke-opacity='.6' stroke-linecap='round'/>",
            ..SMALL
        }),
        ground: "M2 2h44v44H2z",
    },
    Ready {
        id: "hearts",
        label: english!("Little hearts"),
        corners: "soft",
        large: Drawn {
            begins: 16.0,
            is_repeated: true,
            along: Some((
                "<path d='M0 3.6C-4.6.4-3.8-3-1.9-3-.8-3 0-1.9 0-1.9S.8-3 1.9-3C3.8-3 4.6.4 0 3.6z' fill='@color' \
                 fill-opacity='.8'/>",
                16.0,
                On::Upright(6.0),
            )),
            whole: "<path d='M8 12.6C2 8.4 3 3.9 5.5 3.9 7 3.9 8 5.3 8 5.3s1-1.4 2.5-1.4C13 3.9 14 8.4 8 12.6z\
                    m80 0c-6-4.2-5-8.7-2.5-8.7 1.5 0 2.5 1.4 2.5 1.4s1-1.4 2.5-1.4c2.5 0 3.5 4.5-2.5 8.7z\
                    m0 80c-6-4.2-5-8.7-2.5-8.7 1.5 0 2.5 1.4 2.5 1.4s1-1.4 2.5-1.4c2.5 0 3.5 4.5-2.5 8.7z\
                    m-80 0c-6-4.2-5-8.7-2.5-8.7 1.5 0 2.5 1.4 2.5 1.4s1-1.4 2.5-1.4c2.5 0 3.5 4.5-2.5 8.7z' \
                    fill='@color'/>",
            ..LARGE
        },
        small: Some(Drawn {
            begins: 8.0,
            is_repeated: true,
            along: Some((
                "<path d='M0 2.2C-2.8.3-2.3-1.8-1.2-1.8-.5-1.8 0-1.1 0-1.1S.5-1.8 1.2-1.8C2.3-1.8 2.8.3 0 2.2z' \
                 fill='@color' fill-opacity='.8'/>",
                8.0,
                On::Upright(3.4),
            )),
            whole: "<path d='M4.2 6.8C.8 4.4 1.4 1.9 2.8 1.9c.9 0 1.4.8 1.4.8s.5-.8 1.4-.8C7 1.9 7.6 4.4 4.2 6.8z\
                    m39.6 0c-3.4-2.4-2.8-4.9-1.4-4.9.9 0 1.4.8 1.4.8s.5-.8 1.4-.8c1.4 0 2 2.5-1.4 4.9z\
                    m0 39.6c-3.4-2.4-2.8-4.9-1.4-4.9.9 0 1.4.8 1.4.8s.5-.8 1.4-.8c1.4 0 2 2.5-1.4 4.9z\
                    m-39.6 0c-3.4-2.4-2.8-4.9-1.4-4.9.9 0 1.4.8 1.4.8s.5-.8 1.4-.8c1.4 0 2 2.5-1.4 4.9z' \
                    fill='@color'/>",
            ..SMALL
        }),
        ground: "M6 0h36a6 6 0 0 1 6 6v36a6 6 0 0 1-6 6H6a6 6 0 0 1-6-6V6a6 6 0 0 1 6-6z",
    },
    Ready {
        id: "lights",
        // For translators: a frame: a string of little colored lamps along the upper edge.
        label: english!("String of lights"),
        corners: "soft",
        large: Drawn {
            begins: 16.0,
            is_repeated: true,
            whole: "<path d='M0 1.4Q8 6 16 1.4Q24 6 32 1.4Q40 6 48 1.4Q56 6 64 1.4Q72 6 80 1.4Q88 6 96 1.4' \
                    fill='none' stroke='@quiet' stroke-width='1.1'/><path d='M6.9 3.5h2.2v2H6.9zm16 \
                    0h2.2v2h-2.2zm16 0h2.2v2h-2.2zm16 0h2.2v2h-2.2zm16 0h2.2v2h-2.2zm16 0h2.2v2h-2.2z' \
                    fill='@quiet'/><circle cx='8' cy='8.2' r='6' fill='@blue' fill-opacity='.18'/><circle \
                    cx='72' cy='8.2' r='6' fill='@blue' fill-opacity='.18'/><path d='M8 5.2c2 0 2.7 1.4 2.7 2.8 \
                    0 1.8-1.3 3-2.7 4.4-1.4-1.4-2.7-2.6-2.7-4.4 0-1.4.7-2.8 2.7-2.8zM72 5.2c2 0 2.7 1.4 2.7 2.8 \
                    0 1.8-1.3 3-2.7 4.4-1.4-1.4-2.7-2.6-2.7-4.4 0-1.4.7-2.8 2.7-2.8z' fill='@blue'/><circle \
                    cx='24' cy='8.2' r='6' fill='@red' fill-opacity='.18'/><circle cx='88' cy='8.2' r='6' \
                    fill='@red' fill-opacity='.18'/><path d='M24 5.2c2 0 2.7 1.4 2.7 2.8 0 1.8-1.3 3-2.7 \
                    4.4-1.4-1.4-2.7-2.6-2.7-4.4 0-1.4.7-2.8 2.7-2.8zM88 5.2c2 0 2.7 1.4 2.7 2.8 0 1.8-1.3 3-2.7 \
                    4.4-1.4-1.4-2.7-2.6-2.7-4.4 0-1.4.7-2.8 2.7-2.8z' fill='@red'/><circle cx='40' cy='8.2' \
                    r='6' fill='@yellow' fill-opacity='.18'/><path d='M40 5.2c2 0 2.7 1.4 2.7 2.8 0 1.8-1.3 \
                    3-2.7 4.4-1.4-1.4-2.7-2.6-2.7-4.4 0-1.4.7-2.8 2.7-2.8z' fill='@yellow'/><circle cx='56' \
                    cy='8.2' r='6' fill='@green' fill-opacity='.18'/><path d='M56 5.2c2 0 2.7 1.4 2.7 2.8 0 \
                    1.8-1.3 3-2.7 4.4-1.4-1.4-2.7-2.6-2.7-4.4 0-1.4.7-2.8 2.7-2.8z' fill='@green'/>",
            ..LARGE
        },
        small: None,
        ground: SQUARE,
    },
];
