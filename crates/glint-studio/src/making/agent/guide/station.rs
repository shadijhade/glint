//! The guide's second example: a station on the sea floor at night, for how to draw with light. A test makes it again.

use super::steps::{Step, svg};
use serde_json::json;
use std::sync::LazyLock;

const HEAD: &str = "<svg viewBox='0 0 2000 100'><defs>
<linearGradient id='w' x1='0' x2='0' y1='0' y2='1'><stop offset='0' stop-color='#135066'/>
<stop offset='1' stop-color='#062331'/></linearGradient>
<linearGradient id='r' x1='0' x2='0' y1='0' y2='1'><stop offset='0' stop-color='#fff' stop-opacity='.16'/>
<stop offset='1' stop-color='#fff' stop-opacity='0'/></linearGradient>
<linearGradient id='l' x1='1' x2='0' y1='0' y2='0'><stop offset='0' stop-color='#ffcf87' stop-opacity='.62'/>
<stop offset='1' stop-color='#ffcf87' stop-opacity='0'/></linearGradient>
<linearGradient id='q' x1='0' x2='1' y1='0' y2='0'><stop offset='0' stop-color='#ffe9b8' stop-opacity='.6'/>
<stop offset='1' stop-color='#ffe9b8' stop-opacity='0'/></linearGradient>
<radialGradient id='g'><stop offset='0' stop-color='#ffcf87' stop-opacity='.5'/>
<stop offset='1' stop-color='#ffcf87' stop-opacity='0'/></radialGradient>
<g id='k' fill='none' stroke-linecap='round'>
<path d='M0 0C-7-12 7-24 0-37S6-60 1-72' stroke='#1d6a5c' stroke-width='3'/>
<path d='M-1-10c-6-1-9-5-10-9M1-20c6-1 9-5 10-9M0-34c-6-1-9-5-10-9M2-46c6-1 8-5 9-9'
stroke='#2f8a70' stroke-width='4'/></g>
<path id='s' d='M0 0c3-3.5 9-3.5 12 0-3 3.5-9 3.5-12 0zM1 0l-5-3.2v6.4z'/>
<g id='o'><circle r='6.2' fill='#8ea6a8'/><circle r='4.5' fill='#ffcf87'/></g></defs>
<rect width='2000' height='100' fill='url(#w)'/>
<path d='M1210 0h50l-70 100h-90zM1400 0h34l-40 100h-70zM1640 0h70l-60 100h-110zM1800 0h30l-20 100h-50z' fill='url(#r)'/>
<path d='M0 78C160 60 260 70 380 58S640 84 800 66 1080 52 1230 70 1500 76 1620 56 1860 66 2000 50V100H0z'
fill='#0f4355'/>
<path d='M0 90C200 82 420 94 640 88S1080 84 1300 91 1700 86 2000 90V100H0z' fill='#1a4a56'/>
<use href='#k' x='700' y='92'/><use href='#k' transform='translate(724 94) scale(.7)'/>
<use href='#k' transform='translate(1010 90) scale(.85)'/><use href='#k' transform='translate(1286 94) scale(-1 1)'/>
<use href='#k' transform='translate(1716 92) scale(.95)'/>
<use href='#k' transform='translate(1736 93) scale(-.65 .65)'/>
<g fill='#ffb65c'><use href='#s' x='1330' y='30'/><use href='#s' x='1352' y='38'/><use href='#s' x='1350' y='24'/>
<use href='#s' x='1374' y='31'/><use href='#s' x='1392' y='41'/></g>
<path d='M1640 46L1742 24V72L1640 52z' fill='url(#q)'/><path d='M1564 42l-8-7v22l8-7z' fill='#d98a2b'/>
<rect x='1562' y='34' width='78' height='25' rx='12.5' fill='#ffb65c'/>
<path d='M1574 34h54a12.5 12.5 0 0 1 11 7h-76a12.5 12.5 0 0 1 11-7z' fill='#fff' fill-opacity='.35'/>
<path d='M1588 34l3-10h18l4 10z' fill='#d98a2b'/><circle cx='1624' cy='46' r='8' fill='#0a2430'/>
<circle cx='1624' cy='46' r='5.5' fill='#ffe9b8'/><circle cx='1600' cy='47' r='4' fill='#0a2430'/>
<circle cx='1896' cy='44' r='86' fill='url(#g)'/><path d='M1814 60L1700 44V96L1814 68z' fill='url(#l)'/>
<path d='M1862 76l-7 16M1938 76l7 16M1900 78v14' stroke='#8ea6a8' stroke-width='4' stroke-linecap='round'/>
<rect x='1816' y='52' width='36' height='25' rx='5' fill='#8ea6a8'/>
<rect x='1826' y='61' width='15' height='16' rx='3' fill='#0a2430'/><circle cx='1815' cy='64' r='4' fill='#ffcf87'/>
<path d='M1940 58h28v10h-28z' fill='#8ea6a8'/><circle cx='1971' cy='63' r='16' fill='#c9d6d2'/>
<path d='M1957 56a16 16 0 0 1 28 0z' fill='#eef6ef'/><g transform='translate(1971 64) scale(1.25)'><use href='#o'/></g>
<path d='M1873 50a27 27 0 0 1 54 0z' fill='#ffcf87'/>
<path d='M1886 50V40M1882 40c-1-6 3-8 4-11 1 3 5 5 4 11zM1908 50c0-6 1-9 5-9s5 3 5 9z' fill='#0a2430' stroke='#0a2430'/>
<path d='M1873 50a27 27 0 0 1 54 0M1900 23V9' fill='none' stroke='#8ea6a8' stroke-width='2.5'/>
<path d='M1879 40a22 22 0 0 1 9-10' fill='none' stroke='#fff' stroke-width='2.5' stroke-linecap='round'/>
<circle cx='1900' cy='7.5' r='3.4' fill='#ff6b57'/>
<rect x='1846' y='49' width='108' height='29' rx='13' fill='#c9d6d2'/>
<path d='M1859 49h82a13 13 0 0 1 12 8h-106a13 13 0 0 1 12-8z' fill='#eef6ef'/>
<use href='#o' x='1868' y='64'/><use href='#o' x='1889' y='64'/>
<use href='#o' x='1910' y='64'/><use href='#o' x='1931' y='64'/>
</svg>";

const SCENE: &str = "<svg viewBox='0 0 1600 1000'><defs><g id='k' fill='none' stroke-linecap='round'>
<path d='M0 0C-40-70 40-130 0-200S36-330 6-400' stroke-width='12'/>
<path d='M-4-50c-34-4-52-26-58-52M4-108c34-4 52-26 58-52M0-180c-34-4-52-26-58-52M12-250c34-4 48-26 54-52'
stroke-width='22'/>
</g></defs><path d='M0 860C160 780 300 820 460 860S900 800 1160 850 1480 800 1600 840V1000H0z' fill='@teal-20'/>
<g stroke='@green-20'><use href='#k' transform='translate(300 960) scale(1.15)'/>
<use href='#k' transform='translate(1290 960) scale(-1.1 1.1)'/></g>
<g stroke='@green-40'><use href='#k' transform='translate(60 1000) scale(1.25)'/>
<use href='#k' transform='translate(190 1000) scale(-.95 .95)'/>
<use href='#k' transform='translate(352 1000) scale(.8)'/>
<use href='#k' transform='translate(1420 1000)'/></g>
<path d='M0 950C200 920 420 975 700 955S1300 930 1600 960V1000H0z' fill='@yellow-20'/></svg>";

const PORTHOLE: &str = "<svg viewBox='0 0 48 48'><circle cx='24' cy='24' r='21.5' fill='@folder'/>
<path d='M2.5 24a21.5 21.5 0 0 1 43 0h-5a16.5 16.5 0 0 0-33 0z' fill='#fff' fill-opacity='.35'/>
<circle cx='24' cy='24' r='15.5' fill='#08303f'/>
<path d='M8.7 26.5a15.5 15.5 0 0 0 30.6 0c-5 3-8-2-13 0s-11 2.5-17.6 0z' fill='#0f4d5f'/>
<path d='M16 25c4-6 12-6 17 0-5 6-13 6-17 0zM18 25l-6-4.5v9z' fill='#ffc777'/>
<circle cx='28.5' cy='23.7' r='1.4' fill='#08303f'/>
<path d='M13.5 20a11.5 11.5 0 0 1 6-6.5' stroke='#fff' stroke-opacity='.6' stroke-width='2.2' stroke-linecap='round'
fill='none'/>
</svg>";

/// All steps of it.
pub static STATION: LazyLock<Vec<Step>> = LazyLock::new(|| {
    vec![
        Step {
            says: "The wish was “dark, calm, a bit magical”. The idea: a small station on the sea floor, and \
                   somebody is at home. So the window goes from deep blue-green to almost black, everything that \
                   shines is one warm lamp color, and that is the accent. Panels are islands in the water, and \
                   one sees through them a little.",
            tool: "change_theme",
            input: json!({
                "step": "Deep water, warm lamps",
                "see": "window",
                "changes": {
                    "backdrop": "solid",
                    "corners": "round",
                    "sheet": "islands",
                    "seeThrough": 60,
                    "depth": "deep",
                    "tabs": "top",
                    "barShape": "floating",
                    "address": "pill",
                    "motion": "slow",
                    "head": "huge",
                    "headPicture": false,
                    "headChips": false,
                    "headBand": false,
                    "headFont": "Bahnschrift",
                    "headCase": "upper",
                    "headWeight": "semibold",
                    "glowFrom": "own",
                    "glowShape": "lamp",
                    "glowStrength": 45,
                    "weather": "bubbles",
                    "weatherStrength": 8,
                    "dark": {
                        "window": "#0a2735 to #030b13 at 180",
                        "sheet": "#0a1e2a",
                        "panel": "#123243",
                        "text": "#e2f3ec",
                        "quiet": "#8db0b2",
                        "accent": "#ffb65c",
                        "folder": "#35a99f",
                        "glow": "#1f7f95",
                        "weatherColor": "#7fd3d2",
                        "red": "#ff8d78",
                        "orange": "#ffae66",
                        "yellow": "#ffd87a",
                        "green": "#86d79c",
                        "teal": "#56cfc4",
                        "blue": "#74b8ef",
                        "purple": "#aca0ef",
                        "pink": "#f49dc0",
                    },
                    "light": {
                        "window": "#b9e3de to #dcf1e8 at 180",
                        "sheet": "#f7fbf5",
                        "panel": "#ffffff",
                        "text": "#12343e",
                        "quiet": "#3d5c64",
                        "accent": "#a63e1c",
                        "folder": "#1e8a8c",
                        "glow": "#fff3c4",
                        "weatherColor": "#3b9a9b",
                    },
                },
            }),
        },
        Step {
            says: "A header with a ground of its own, from edge to edge: water from light to dark, shafts of light \
                   from above, a far ridge, the floor. The station stands at x 1816-1987 with its legs on the \
                   floor at y 92, and the small boat is at x 1556-1640 with a beam. What makes it glow: a round \
                   gradient that fades out behind the dome, beams as gradients from .6 to 0, and lamps in the \
                   one warm color. Nothing else is bright.",
            tool: "draw",
            input: json!({
                "name": "head",
                "step": "A station on the sea floor",
                "svg": svg(HEAD),
            }),
        },
        Step {
            says: "By day it is the same place, as `head-light`: water #8fd9d3 to #4fb5b4, sand #ecd9a3, a white \
                   hull, the dome in pale glass, and the light of the lamps at .25. Behind the window a forest \
                   of kelp, very quiet, in names of colors:",
            tool: "draw",
            input: json!({
                "name": "scene",
                "step": "A forest of kelp",
                "svg": svg(SCENE),
            }),
        },
        Step {
            says: "A folder is a porthole, and one sees in it what the folder is for: a fish, a piano-shaped shell \
                   for music, coral for pictures. Here is the first:",
            tool: "draw",
            input: json!({
                "name": "folder",
                "step": "Portholes for folders",
                "svg": svg(PORTHOLE),
            }),
        },
        Step {
            says: "What was weak at first: the bubbles were amber, as weather has the accent's color by itself, so \
                   `weatherColor` was named. The light window was darker (#a9dcd8), and Glint turned the accent \
                   brown to have it read there, so the window became brighter. Then the end:",
            tool: "finish",
            input: json!({
                "name": "Forty Fathoms",
                "about": "A small station on the sea floor, its lamps lit, and a porthole for every folder.",
                "tags": ["night", "calm", "nature"],
            }),
        },
    ]
});
